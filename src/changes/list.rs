//! The two lists there are at the left of the panel: what has changed, in
//! its groups, and all the files, as a tree. What is in them, in which
//! order, and what is left of them by what is typed.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::{
    Name, composed, shown,
    wire::{Change, Count, Counts, Entry, Level, Names, Node, Side, Status},
};

/// So many changed files in one folder, in one group, are one row that
/// opens; and so many in the folders in it, where none of those has that
/// many by itself.
const MANY: usize = 30;
const MANY_WITHIN: usize = 150;
/// The most rows that what is typed brings up out of all the files.
pub const MATCHES_MOST: usize = 500;

/// What is typed to narrow a list: a file is left in it if its path has
/// every one of the words in it, in any order, in capitals or not.
pub struct Filter(Vec<String>);

impl Filter {
    pub fn new(typed: &str) -> Self {
        let typed = composed(typed);
        Self(typed.split_whitespace().map(str::to_lowercase).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether it leaves a path in, given as `small` gives it.
    pub fn keeps(&self, path: &str) -> bool {
        self.0.iter().all(|word| path.contains(word.as_str()))
    }
}

/// A path as what is typed is held to it: in small letters, and with its
/// accents put together.
pub fn small(path: &Name) -> String {
    composed(&path.text()).to_lowercase()
}

/// A changed file, by which group it is in.
pub type Key = (Side, Name);

/// A row of the list of changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Gap,
    Group(&'static str, u64),
    /// A file, by its place in the list; `under` a folder that is open
    /// above it.
    File {
        at: usize,
        under: bool,
    },
    /// A folder with very many: how many, and what they come to.
    Folder {
        key: Key,
        files: u32,
        lines: (u64, u64),
        open: bool,
    },
}

/// What has changed in a project, as it was last read.
#[derive(Clone, Debug, Default)]
pub struct Changed {
    pub status: Status,
    /// By file, and then by which group it is in (there may be two).
    counts: HashMap<Name, Vec<Count>>,
    /// The counts have come, all of them or (`partly`) not.
    pub counted: Option<bool>,
    /// What the files and their counts come to, for every frame to say: how
    /// many files there are, how many lines, and the most of one file.
    files: u64,
    lines: (u64, u64),
    most: u64,
}

impl Changed {
    pub fn new(status: Status) -> Self {
        let mut changed = Self {
            status,
            ..Self::default()
        };
        changed.add_up();
        changed
    }

    /// The counts there were, for as long as those of this reading have not
    /// come: for a file that is in both. (With the same files, they are as
    /// good as its own.)
    pub fn counts_from(&mut self, was: &Self) {
        self.counts.clone_from(&was.counts);
        self.counted = (was.counted).filter(|_| was.status.files == self.status.files);
        self.add_up();
    }

    pub fn count_in(&mut self, counts: Counts) {
        self.counted = Some(counts.partly);
        self.counts.clear();
        for count in counts.files {
            let of_file = self.counts.entry(count.path.clone()).or_default();
            of_file.push(count);
        }
        self.add_up();
    }

    fn add_up(&mut self) {
        let files = &self.status.files;
        let (mut lines, mut most) = ((0, 0), 0);
        for count in files.iter().filter_map(|change| self.count(change)) {
            let (plus, minus) = (u64::from(count.plus), u64::from(count.minus));
            lines = (lines.0 + plus, lines.1 + minus);
            most = plus.max(minus).max(most);
        }
        let paths: HashSet<&Name> = files.iter().map(|change| &change.path).collect();
        self.files = paths.len() as u64;
        (self.lines, self.most) = (lines, most);
    }

    pub fn count(&self, change: &Change) -> Option<&Count> {
        let of_file = self.counts.get(&change.path)?;
        of_file.iter().find(|count| count.side == change.side)
    }

    /// How many files have changed (one that is staged and has changed
    /// again since is one).
    pub fn files(&self) -> u64 {
        self.files + self.status.more
    }

    /// Lines put in and taken out, in all; none before they are counted.
    pub fn lines(&self) -> Option<(u64, u64)> {
        self.counted.map(|_| self.lines)
    }

    /// The most lines put in or taken out that the list has to say, with the
    /// folders in it that are one row.
    pub fn most(&self, rows: &[Row]) -> u64 {
        let folders = rows.iter().filter_map(|row| match row {
            Row::Folder { lines, .. } => Some(lines.0.max(lines.1)),
            _ => None,
        });
        folders.fold(self.most, u64::max)
    }

    /// Which letter a file has in the tree: the one that says most, if it
    /// is in two groups. By its name with its accents put together: git's
    /// word for a file is held to the disk's.
    pub fn letters(&self) -> HashMap<Name, char> {
        let mut letters: HashMap<Name, char> = HashMap::new();
        for change in &self.status.files {
            let path = change.path.composed().into_owned();
            let letter = letters.entry(path).or_insert(change.letter);
            let says = |letter: char| "!DARCUTM".find(letter).unwrap_or(9);
            if says(change.letter) < says(*letter) {
                *letter = change.letter;
            }
        }
        letters
    }

    /// The rows of the list: the groups, with what is in each. With
    /// nothing staged there is one group: then there is nothing to tell
    /// apart. `open` are the folders that are open, of those that are one
    /// row; with something typed there are no such rows.
    pub fn rows(&self, open: &HashSet<Key>, filter: &Filter) -> Vec<Row> {
        let files = &self.status.files;
        let staged = files.iter().any(|change| change.side == Side::Staged);
        let groups: &[(&'static str, &[Side])] = if staged {
            &[
                ("Conflicts", &[Side::Conflict]),
                ("Staged", &[Side::Staged]),
                ("Not staged", &[Side::Unstaged]),
                ("New files", &[Side::New]),
            ]
        } else {
            &[
                ("Conflicts", &[Side::Conflict]),
                ("Changed", &[Side::Unstaged, Side::New]),
            ]
        };
        let mut rows = Vec::new();
        for (title, sides) in groups {
            let mut listed = Vec::new();
            let mut count = 0;
            for side in *sides {
                let kept: Vec<usize> = (0..files.len())
                    .filter(|&at| files[at].side == *side)
                    .filter(|&at| {
                        let change = &files[at];
                        filter.is_empty()
                            || filter.keeps(&small(&change.path))
                            || change
                                .was
                                .as_ref()
                                .is_some_and(|was| filter.keeps(&small(was)))
                    })
                    .collect();
                count += kept.len() as u64;
                self.files_in(&kept, *side, filter.is_empty(), open, &mut listed);
            }
            if listed.is_empty() {
                continue;
            }
            if !rows.is_empty() {
                rows.push(Row::Gap);
            }
            rows.push(Row::Group(title, count));
            rows.append(&mut listed);
        }
        rows
    }

    /// The files of one kind in a group, with a folder that has very many
    /// of them as one row.
    fn files_in(
        &self,
        kept: &[usize],
        side: Side,
        may_fold: bool,
        open: &HashSet<Key>,
        rows: &mut Vec<Row>,
    ) {
        let files = &self.status.files;
        let folded = if may_fold {
            crowded(kept.iter().map(|&at| &files[at].path))
        } else {
            BTreeSet::new()
        };
        // Which of those folders a file is in: the nearest.
        let folder_of = |path: &Name| path.folders().filter(|dir| folded.contains(dir)).last();
        let mut inside: HashMap<Name, (u32, (u64, u64))> = HashMap::new();
        for &at in kept {
            if let Some(dir) = folder_of(&files[at].path) {
                let (count, lines) = inside.entry(dir).or_default();
                *count += 1;
                if let Some(of_file) = self.count(&files[at]) {
                    lines.0 += u64::from(of_file.plus);
                    lines.1 += u64::from(of_file.minus);
                }
            }
        }
        let mut done: HashSet<Name> = HashSet::new();
        for &at in kept {
            let folder = folder_of(&files[at].path);
            let Some(dir) = folder else {
                rows.push(Row::File { at, under: false });
                continue;
            };
            let key = (side, dir.clone());
            let is_open = open.contains(&key);
            if done.insert(dir.clone()) {
                let (files_in, lines) = inside[&dir];
                rows.push(Row::Folder {
                    files: files_in,
                    lines,
                    open: is_open,
                    key,
                });
                // All of its files with it, those that come later too.
                if is_open {
                    let of_it = kept
                        .iter()
                        .filter(|&&at| folder_of(&files[at].path).as_ref() == Some(&dir));
                    rows.extend(of_it.map(|&at| Row::File { at, under: true }));
                }
            }
        }
    }
}

/// The folders that have very many of some files: for each file the
/// deepest, so that what is about it is still seen for itself.
fn crowded<'a>(paths: impl Iterator<Item = &'a Name>) -> BTreeSet<Name> {
    // How many are in each folder, those in folders within it too; and how
    // many are in it and in none of those.
    let mut within: HashMap<Name, usize> = HashMap::new();
    let mut direct: HashMap<Name, usize> = HashMap::new();
    for path in paths {
        for dir in path.folders() {
            *within.entry(dir).or_default() += 1;
        }
        *direct.entry(Name::new(path.dir())).or_default() += 1;
    }
    // From the deepest up: a folder's own are those that are in none of
    // the crowded ones in it.
    let mut dirs: Vec<(Name, usize)> = within.into_iter().collect();
    dirs.sort_by_key(|(dir, _)| {
        std::cmp::Reverse(dir.bytes().iter().filter(|b| **b == b'/').count())
    });
    let mut taken: HashMap<Name, usize> = HashMap::new();
    let mut crowded = BTreeSet::new();
    for (dir, files) in dirs {
        let in_others = taken.get(&dir).copied().unwrap_or(0);
        let own = files - in_others;
        let mut gone = in_others;
        if own >= MANY_WITHIN || direct.get(&dir).is_some_and(|files| *files >= MANY) {
            crowded.insert(dir.clone());
            gone = files;
        }
        if gone > 0 && !dir.dir().is_empty() {
            *taken.entry(Name::new(dir.dir())).or_default() += gone;
        }
    }
    crowded
}

// ---- all files ---------------------------------------------------------------

/// A row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leaf {
    Node {
        path: Name,
        depth: u16,
        node: Node,
        ignored: bool,
        /// How it has changed, if it has.
        letter: Option<char>,
        /// Something in this folder has.
        inside: bool,
        open: bool,
    },
    /// Something said in the place of what a folder holds.
    Note(u16, String),
}

/// All the files of a project, as far as they have been looked at. (Folders
/// go by their names with their accents put together, and what is in them
/// has the names it has on the disk.)
#[derive(Clone, Debug, Default)]
pub struct Tree {
    levels: HashMap<Name, Level>,
    pub open: BTreeSet<Name>,
    /// Every name there is, once something has been typed: with each in
    /// small letters.
    names: Option<(Names, Vec<String>)>,
}

impl Tree {
    pub fn put(&mut self, level: Level) {
        self.levels
            .insert(level.path.composed().into_owned(), level);
    }

    pub fn has(&self, path: &Name) -> bool {
        self.levels.contains_key(&*path.composed())
    }

    pub fn is_open(&self, path: &Name) -> bool {
        self.open.contains(&*path.composed())
    }

    /// Open a folder, or shut it.
    pub fn turn(&mut self, path: &Name, open: bool) {
        let path = path.composed().into_owned();
        if open {
            self.open.insert(path);
        } else {
            self.open.remove(&path);
        }
    }

    pub fn put_names(&mut self, names: Names, small: Vec<String>) {
        self.names = Some((names, small));
    }

    pub fn has_names(&self) -> bool {
        self.names.is_some()
    }

    pub fn more_names(&self) -> bool {
        self.names.as_ref().is_some_and(|(names, _)| names.more)
    }

    /// The folders that are open and have not been looked at: the top is
    /// always open.
    pub fn unread(&self) -> Vec<Name> {
        std::iter::once(Name::default())
            .chain(self.open.iter().cloned())
            .filter(|path| !self.levels.contains_key(path))
            .collect()
    }

    /// The folders that are shown, to be read again.
    pub fn shown_folders(&self) -> Vec<Name> {
        std::iter::once(Name::default())
            .chain(self.open.iter().cloned())
            .collect()
    }

    /// Open every folder on the way to a file.
    pub fn open_to(&mut self, path: &Name) {
        self.open.extend(path.composed().folders());
    }

    /// The tree as it is open now, with `letters` for what has changed. A
    /// file that is gone is where it was.
    pub fn rows(&self, letters: &HashMap<Name, char>) -> Vec<Leaf> {
        let mut inside: HashSet<Name> = HashSet::new();
        let mut gone: HashMap<Name, Vec<Name>> = HashMap::new();
        for (path, letter) in letters {
            inside.extend(path.folders());
            if *letter == 'D' {
                gone.entry(Name::new(path.dir()))
                    .or_default()
                    .push(path.clone());
            }
        }
        let mut rows = Vec::new();
        self.level(
            (&Name::default(), &Name::default()),
            0,
            false,
            letters,
            (&inside, &gone),
            &mut rows,
        );
        rows
    }

    /// What is in one folder, given its name as it goes by here and as the
    /// disk has it.
    fn level(
        &self,
        (at, on_disk): (&Name, &Name),
        depth: u16,
        ignored: bool,
        letters: &HashMap<Name, char>,
        marks: (&HashSet<Name>, &HashMap<Name, Vec<Name>>),
        rows: &mut Vec<Leaf>,
    ) {
        let Some(level) = self.levels.get(at) else {
            rows.push(Leaf::Note(depth, "…".to_owned()));
            return;
        };
        let (inside, gone) = marks;
        // What is gone goes among the files that are there, by its name.
        let name_of = |entry: &Entry| Name::new(&entry.name[..]).composed().into_owned();
        let there: HashSet<Name> = level.entries.iter().map(name_of).collect();
        let mut entries: Vec<(Entry, bool)> = level
            .entries
            .iter()
            .map(|entry| (entry.clone(), false))
            .collect();
        for path in gone.get(at).into_iter().flatten() {
            let name = path.bytes()[path.dir().len()..]
                .strip_prefix(b"/")
                .unwrap_or(path.bytes());
            if !there.contains(&Name::new(name)) {
                let entry = Entry {
                    name: name.to_vec(),
                    node: Node::File,
                    ignored: false,
                };
                entries.push((entry, true));
            }
        }
        if entries.len() > level.entries.len() {
            entries.sort_by_cached_key(|(entry, _)| {
                (entry.node != Node::Folder, small(&name_of(entry)))
            });
        }
        if let Some(why) = &level.why {
            rows.push(Leaf::Note(depth, why.clone()));
        } else if entries.is_empty() {
            rows.push(Leaf::Note(depth, "empty".to_owned()));
        }
        for (entry, _) in entries {
            let (path, disk) = (at.join(name_of(&entry).bytes()), on_disk.join(&entry.name));
            let open = entry.node == Node::Folder && self.open.contains(&path);
            let ignored = ignored || entry.ignored;
            rows.push(Leaf::Node {
                depth,
                node: entry.node,
                ignored,
                letter: letters.get(&path).copied(),
                inside: inside.contains(&path),
                open,
                path: disk.clone(),
            });
            if open {
                self.level((&path, &disk), depth + 1, ignored, letters, marks, rows);
            }
        }
        if level.more {
            rows.push(Leaf::Note(depth, "… and others".to_owned()));
        }
    }

    /// The files whose paths what is typed leaves in: the first of them,
    /// and how many there are.
    pub fn matches(&self, filter: &Filter, letters: &HashMap<Name, char>) -> (Vec<Leaf>, usize) {
        let Some((names, small)) = &self.names else {
            return (vec![Leaf::Note(0, "…".to_owned())], 0);
        };
        let mut rows = Vec::new();
        let mut count = 0;
        // (A shorter path is the likelier one; and those with the words in
        // the file's own name come before those with them in a folder's.)
        let mut found: Vec<(bool, usize, usize)> = Vec::new();
        for (at, path) in small.iter().enumerate() {
            if filter.keeps(path) {
                count += 1;
                let name = path.rsplit('/').next().unwrap_or(path);
                found.push((!filter.keeps(name), path.len(), at));
            }
        }
        found.sort_unstable();
        for (_, _, at) in found.into_iter().take(MATCHES_MOST) {
            let path = names.names[at].clone();
            rows.push(Leaf::Node {
                depth: 0,
                node: Node::File,
                ignored: false,
                letter: letters.get(&*path.composed()).copied(),
                inside: false,
                open: false,
                path,
            });
        }
        if rows.is_empty() {
            rows.push(Leaf::Note(0, "no file has that in its name".to_owned()));
        }
        (rows, count)
    }
}

/// A file's name and the folder it is in, as they are shown.
pub fn parts(path: &Name) -> (String, String) {
    (
        shown(&path.file()),
        shown(&String::from_utf8_lossy(path.dir())),
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn change(side: Side, letter: char, path: &str) -> Change {
        Change {
            side,
            letter,
            path: Name::new(path),
            was: None,
            modes: (0, 0),
            size: None,
            modified: None,
            folder: false,
            sub: None,
            filter: None,
            clash: None,
            lfs: false,
        }
    }

    pub fn changed(files: Vec<Change>) -> Changed {
        Changed::new(Status {
            files,
            ..Status::default()
        })
    }

    fn said(changed: &Changed, open: &HashSet<Key>, typed: &str) -> Vec<String> {
        (changed.rows(open, &Filter::new(typed)).into_iter())
            .map(|row| match row {
                Row::Gap => String::new(),
                Row::Group(title, n) => format!("{title} {n}"),
                Row::File { at, under } => {
                    let change = &changed.status.files[at];
                    let lead = if under { "  " } else { "" };
                    format!("{lead}{} {}", change.letter, change.path.text())
                }
                Row::Folder {
                    key, files, open, ..
                } => {
                    format!("{} {} {files}", if open { "v" } else { ">" }, key.1.text())
                }
            })
            .collect()
    }

    #[test]
    fn what_is_staged_is_told_apart_and_only_then() {
        let mut files = vec![
            change(Side::Unstaged, 'M', "b"),
            change(Side::Unstaged, 'D', "c"),
            change(Side::New, 'U', "a"),
        ];
        let none = HashSet::new();
        assert_eq!(
            said(&changed(files.clone()), &none, ""),
            ["Changed 3", "M b", "D c", "U a"]
        );
        files.push(change(Side::Staged, 'A', "z"));
        files.push(change(Side::Conflict, '!', "both"));
        assert_eq!(
            said(&changed(files), &none, ""),
            [
                "Conflicts 1",
                "! both",
                "",
                "Staged 1",
                "A z",
                "",
                "Not staged 2",
                "M b",
                "D c",
                "",
                "New files 1",
                "U a"
            ]
        );
        assert!(said(&changed(Vec::new()), &none, "").is_empty());
    }

    #[test]
    fn what_is_typed_narrows_the_list_by_every_word_of_it() {
        let mut renamed = change(Side::Staged, 'R', "src/money/round.ts");
        renamed.was = Some(Name::new("src/Cart/round.ts"));
        let files = vec![
            renamed,
            change(Side::Unstaged, 'M', "src/cart/totals.ts"),
            change(Side::Unstaged, 'M', "src/tax/rates.ts"),
        ];
        let list = |typed: &str| said(&changed(files.clone()), &HashSet::new(), typed);
        assert_eq!(list("tax"), ["Not staged 1", "M src/tax/rates.ts"]);
        assert_eq!(list(" TS cart ").len(), 5);
        assert_eq!(
            list("cart totals"),
            ["Not staged 1", "M src/cart/totals.ts"]
        );
        assert!(list("nothing like it").is_empty());
    }

    #[test]
    fn a_folder_with_very_many_is_one_row_that_opens() {
        let mut files: Vec<Change> = (0..168)
            .map(|n| change(Side::Staged, 'M', &format!("src/api/generated/f{n:03}.ts")))
            .collect();
        files.push(change(Side::Staged, 'A', "src/api/client.ts"));
        files.push(change(Side::Staged, 'M', "package.json"));
        // Spread over folders none of which has many.
        for dir in 0..40 {
            for n in 0..4 {
                files.push(change(Side::New, 'U', &format!("vendor/lib{dir}/{n}.js")));
            }
        }
        for n in 0..29 {
            files.push(change(Side::New, 'U', &format!("few/{n:02}")));
        }
        files.sort_by(|a, b| (a.side, &a.path).cmp(&(b.side, &b.path)));
        let list = changed(files);
        let rows = said(&list, &HashSet::new(), "");
        assert_eq!(
            rows[..4],
            [
                "Staged 170",
                "M package.json",
                "A src/api/client.ts",
                "> src/api/generated 168"
            ]
        );
        assert_eq!(rows[5], "New files 189");
        assert_eq!(
            rows.iter().filter(|row| row.starts_with("U few/")).count(),
            29
        );
        assert_eq!(rows.last().unwrap(), "> vendor 160");
        // Open, its files are under it; and with something typed, there is
        // no such row.
        let open = HashSet::from([(Side::Staged, Name::new("src/api/generated"))]);
        let rows = said(&list, &open, "");
        assert_eq!(
            rows[3..5],
            ["v src/api/generated 168", "  M src/api/generated/f000.ts"]
        );
        assert_eq!(
            rows.iter().filter(|row| row.starts_with("  M")).count(),
            168
        );
        assert_eq!(said(&list, &HashSet::new(), "f00").len(), 11);
        // Every file is in the list once, or in a folder that is.
        let crowd = crowded(list.status.files.iter().map(|c| &c.path));
        let names: Vec<_> = crowd.iter().map(|n| n.text().into_owned()).collect();
        assert_eq!(names, ["src/api/generated", "vendor"]);
    }

    #[test]
    fn files_and_lines_are_added_up() {
        let mut list = changed(vec![
            change(Side::Staged, 'M', "a"),
            change(Side::Unstaged, 'M', "a"),
            change(Side::New, 'U', "b"),
        ]);
        list.status.more = 3;
        assert_eq!((list.files(), list.lines()), (5, None));
        let count = |side, path: &str, plus, minus| Count {
            side,
            path: Name::new(path),
            plus,
            minus,
            binary: false,
        };
        list.count_in(Counts {
            files: vec![
                count(Side::Staged, "a", 1, 2),
                count(Side::Unstaged, "a", 10, 20),
                count(Side::New, "not there now", 100, 200),
            ],
            partly: true,
        });
        assert_eq!((list.lines(), list.counted), (Some((11, 22)), Some(true)));
        assert_eq!(list.count(&list.status.files[1]).unwrap().plus, 10);
        assert_eq!(list.letters()[&Name::new("a")], 'M');
    }

    fn level(path: &str, entries: &[(&str, Node, bool)]) -> Level {
        Level {
            path: Name::new(path),
            entries: (entries.iter())
                .map(|(name, node, ignored)| Entry {
                    name: name.as_bytes().to_vec(),
                    node: *node,
                    ignored: *ignored,
                })
                .collect(),
            more: false,
            why: None,
        }
    }

    fn leaves(rows: &[Leaf]) -> Vec<String> {
        rows.iter()
            .map(|leaf| match leaf {
                Leaf::Note(depth, text) => format!("{}({text})", "  ".repeat(usize::from(*depth))),
                Leaf::Node {
                    path,
                    depth,
                    node,
                    ignored,
                    letter,
                    inside,
                    open,
                } => format!(
                    "{}{}{}{}{}{}",
                    "  ".repeat(usize::from(*depth)),
                    match (node, open) {
                        (Node::Folder, true) => "v ",
                        (Node::Folder, false) => "> ",
                        _ => "",
                    },
                    path.file(),
                    letter.map(|l| format!(" {l}")).unwrap_or_default(),
                    if *inside { " *" } else { "" },
                    if *ignored { " ignored" } else { "" },
                ),
            })
            .collect()
    }

    #[test]
    fn the_tree_is_read_a_folder_at_a_time_and_has_what_is_gone_in_it() {
        let mut tree = Tree::default();
        assert_eq!(tree.unread(), [Name::default()]);
        assert_eq!(leaves(&tree.rows(&HashMap::new())), ["(…)"]);
        tree.put(level(
            "",
            &[
                ("node_modules", Node::Folder, true),
                ("src", Node::Folder, false),
                ("README.md", Node::File, false),
            ],
        ));
        tree.open_to(&Name::new("src/cart/totals.ts"));
        assert_eq!(tree.unread(), [Name::new("src"), Name::new("src/cart")]);
        tree.put(level(
            "src",
            &[
                ("cart", Node::Folder, false),
                ("App.tsx", Node::File, false),
            ],
        ));
        tree.put(level(
            "src/cart",
            &[
                ("a.ts", Node::File, false),
                ("totals.ts", Node::File, false),
            ],
        ));
        tree.open.insert(Name::new("node_modules"));
        tree.put(level("node_modules", &[("x", Node::Folder, false)]));
        let letters = HashMap::from([
            (Name::new("src/cart/totals.ts"), 'M'),
            (Name::new("src/cart/legacy.ts"), 'D'),
            (Name::new("gone/altogether"), 'D'),
        ]);
        assert_eq!(
            leaves(&tree.rows(&letters)),
            [
                "v node_modules ignored",
                "  > x ignored",
                "v src *",
                "  v cart *",
                "    a.ts",
                "    legacy.ts D",
                "    totals.ts M",
                "  App.tsx",
                "README.md",
            ]
        );
        assert!(tree.unread().is_empty());
        // One that cannot be read, one with nothing in it, one with more.
        let mut odd = level("src", &[]);
        assert_eq!(
            {
                tree.put(odd.clone());
                leaves(&tree.rows(&letters))[3].clone()
            },
            "  (empty)"
        );
        odd.why = Some("no".into());
        assert_eq!(
            {
                tree.put(odd.clone());
                leaves(&tree.rows(&letters))[3].clone()
            },
            "  (no)"
        );
        (odd.why, odd.more) = (None, true);
        odd.entries = level("", &[("a", Node::File, false)]).entries;
        tree.put(odd);
        assert_eq!(
            leaves(&tree.rows(&letters))[3..5],
            ["  a", "  (… and others)"]
        );
    }

    #[test]
    fn a_name_with_its_accents_apart_on_the_disk_is_the_one_git_has() {
        // On the disk as many of a Mac's programs write them; in git's word,
        // and as they are typed, put together.
        let (folder, file) = ("Ordner e\u{301}", "Pru\u{308}fung.txt");
        let mut tree = Tree::default();
        tree.put(level(
            "",
            &[(folder, Node::Folder, false), (file, Node::File, false)],
        ));
        tree.open_to(&Name::new("Ordner \u{e9}/\u{fc}.txt"));
        assert_eq!(tree.unread(), [Name::new("Ordner \u{e9}")]);
        // (Asked for by either name, it is that folder.)
        tree.put(level(
            "Ordner \u{e9}",
            &[("u\u{308}.txt", Node::File, false)],
        ));
        let gone = change(Side::Unstaged, 'D', "Ordner \u{e9}/\u{e0}.txt");
        let list = changed(vec![
            change(Side::Unstaged, 'M', "Pr\u{fc}fung.txt"),
            change(Side::Unstaged, 'M', "Ordner \u{e9}/\u{fc}.txt"),
            gone,
        ]);
        let rows = tree.rows(&list.letters());
        assert_eq!(
            leaves(&rows),
            [
                format!("v {folder} *"),
                "  \u{e0}.txt D".to_owned(),
                "  u\u{308}.txt M".to_owned(),
                format!("{file} M")
            ]
        );
        // What is opened is what the disk has.
        let Leaf::Node { path, .. } = &rows[2] else {
            panic!()
        };
        assert_eq!(*path, Name::new(format!("{folder}/u\u{308}.txt")));
        assert_eq!(parts(path), ("\u{fc}.txt".into(), "Ordner \u{e9}".into()));
        for typed in ["pr\u{fc}f", "Pru\u{308}f"] {
            let left = list.rows(&HashSet::new(), &Filter::new(typed));
            assert_eq!(left.len(), 2, "{typed:?}");
        }
        tree.turn(&Name::new(folder), false);
        assert!(!tree.is_open(&Name::new("Ordner \u{e9}")));
    }

    #[test]
    fn what_is_typed_brings_up_files_from_wherever_they_are() {
        let mut tree = Tree::default();
        let letters = HashMap::from([(Name::new("src/cart/totals.ts"), 'M')]);
        let look = |tree: &Tree, typed: &str| {
            let (rows, count) = tree.matches(&Filter::new(typed), &letters);
            (leaves(&rows), count)
        };
        assert_eq!(look(&tree, "x"), (vec!["(…)".to_owned()], 0));
        let names: Vec<Name> = [
            "cart/readme",
            "src/cart/totals.ts",
            "src/cart/Cart.tsx",
            "a",
        ]
        .iter()
        .map(|n| Name::new(*n))
        .collect();
        let small = names.iter().map(|n| n.text().to_lowercase()).collect();
        tree.put_names(Names { names, more: false }, small);
        // By the file's own name first.
        assert_eq!(
            look(&tree, "cart"),
            (
                vec!["Cart.tsx".into(), "readme".into(), "totals.ts M".into()],
                3
            )
        );
        assert_eq!(
            look(&tree, "zzz"),
            (vec!["(no file has that in its name)".to_owned()], 0)
        );
    }
}
