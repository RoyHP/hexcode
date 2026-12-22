//! What git prints for programs to read, taken apart: the list of what has
//! changed (`git status --porcelain=v2 -z`), how many lines of each
//! (`--numstat -z`), and a commit.
//!
//! Names come between zeros and are bytes: whatever a file is called, it is
//! that and nothing else here. What cannot be made out is left out.

use super::{
    Name,
    wire::{Clash, Count, Side},
};

/// The kinds of file git knows, by their modes.
pub const LINK: u32 = 0o120_000;
pub const SUBMODULE: u32 = 0o160_000;
/// The part of a mode that says which kind it is.
pub const KIND: u32 = 0o170_000;

/// Something changed, as git lists it. One file may be here twice: what of
/// it is staged, and what is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raw {
    pub side: Side,
    /// `M`, `A`, `D`, `R`, `C`, `T` as git has them, `U` for a new file and
    /// `!` for a conflict.
    pub letter: char,
    pub path: Name,
    pub was: Option<Name>,
    /// Its mode before and after, where git says it: 0 for no file.
    pub modes: (u32, u32),
    /// What it was before, by git's name for it.
    pub before: String,
    /// And after, where that is staged.
    pub after: String,
    /// A folder that is given as one: with new files in it, or another
    /// repository.
    pub folder: bool,
    /// How it came to be in conflict.
    pub clash: Option<Clash>,
}

/// What `git status` said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// The commit that is checked out; none if there is none yet.
    pub at: Option<String>,
    /// The branch, unless a commit is checked out by itself.
    pub branch: Option<String>,
    pub upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<Raw>,
}

/// Read what `git status --porcelain=v2 --branch -z` printed. A list that
/// was cut off is read as far as it is whole: `cut` leaves the last of it
/// out.
pub fn status(text: &[u8], cut: bool) -> Listed {
    let mut listed = Listed::default();
    let mut lines: Vec<&[u8]> = text.split(|b| *b == 0).collect();
    // (What comes after the last zero: nothing, or the start of a line.)
    lines.pop();
    if cut {
        lines.pop();
    }
    let mut lines = lines.into_iter();
    while let Some(line) = lines.next() {
        match line {
            [b'#', b' ', rest @ ..] => header(&mut listed, &String::from_utf8_lossy(rest)),
            [b'1', b' ', rest @ ..] => {
                if let Some(([xy, sub, mh, mi, mw, hh, hi], path)) = fields(rest) {
                    changed(
                        &mut listed.files,
                        xy,
                        sub,
                        [mh, mi, mw],
                        [hh, hi],
                        path,
                        None,
                    );
                }
            }
            [b'2', b' ', rest @ ..] => {
                let was = lines.next().map(Name::new);
                if let Some(([xy, sub, mh, mi, mw, hh, hi, _], path)) = fields(rest) {
                    changed(
                        &mut listed.files,
                        xy,
                        sub,
                        [mh, mi, mw],
                        [hh, hi],
                        path,
                        was,
                    );
                }
            }
            [b'u', b' ', rest @ ..] => {
                if let Some(([xy, _, _, ours, _, now, _, id, _], path)) = fields(rest) {
                    listed.files.push(Raw {
                        side: Side::Conflict,
                        letter: '!',
                        path: Name::new(path),
                        was: None,
                        modes: (mode(ours), mode(now)),
                        before: text_of(id),
                        after: String::new(),
                        folder: false,
                        clash: Clash::of(&String::from_utf8_lossy(xy)),
                    });
                }
            }
            [b'?', b' ', path @ ..] => {
                let folder = path.ends_with(b"/");
                let path = path.strip_suffix(b"/").unwrap_or(path);
                listed.files.push(Raw {
                    side: Side::New,
                    letter: 'U',
                    path: Name::new(path),
                    was: None,
                    modes: (0, 0),
                    before: String::new(),
                    after: String::new(),
                    folder,
                    clash: None,
                });
            }
            _ => {}
        }
    }
    listed
}

fn header(listed: &mut Listed, line: &str) {
    let Some((what, value)) = line.split_once(' ') else {
        return;
    };
    match what {
        "branch.oid" if value != "(initial)" => listed.at = Some(value.to_owned()),
        "branch.head" if value != "(detached)" => listed.branch = Some(value.to_owned()),
        "branch.upstream" => listed.upstream = true,
        "branch.ab" => {
            for part in value.split(' ') {
                if let Some(ahead) = part.strip_prefix('+') {
                    listed.ahead = ahead.parse().unwrap_or(0);
                } else if let Some(behind) = part.strip_prefix('-') {
                    listed.behind = behind.parse().unwrap_or(0);
                }
            }
        }
        _ => {}
    }
}

/// So many words with a space after each, and then the rest, which is a
/// name and may have spaces in it.
fn fields<const N: usize>(line: &[u8]) -> Option<([&[u8]; N], &[u8])> {
    let mut parts = line.splitn(N + 1, |b| *b == b' ');
    let mut words = [&b""[..]; N];
    for word in &mut words {
        *word = parts.next()?;
    }
    parts
        .next()
        .filter(|path| !path.is_empty())
        .map(|path| (words, path))
}

fn mode(text: &[u8]) -> u32 {
    std::str::from_utf8(text)
        .ok()
        .and_then(|text| u32::from_str_radix(text, 8).ok())
        .unwrap_or(0)
}

fn text_of(id: &[u8]) -> String {
    String::from_utf8_lossy(id).into_owned()
}

/// One line of the list: what of a file is staged, and what is not.
fn changed(
    files: &mut Vec<Raw>,
    xy: &[u8],
    sub: &[u8],
    modes: [&[u8]; 3],
    ids: [&[u8]; 2],
    path: &[u8],
    was: Option<Name>,
) {
    let &[staged, not] = xy else { return };
    let [head, index, disk] = modes.map(mode);
    let mut push = |side, letter: u8, modes, ids: [&[u8]; 2]| {
        let letter = letter as char;
        // (Which of the two the old name belongs to is said by which of
        // the two is a rename.)
        let was = was.clone().filter(|_| matches!(letter, 'R' | 'C'));
        files.push(Raw {
            side,
            // Said to be coming (`git add -N`), it is new.
            letter,
            path: Name::new(path),
            was,
            modes,
            before: text_of(ids[0]),
            after: text_of(ids[1]),
            folder: false,
            clash: None,
        });
    };
    if staged != b'.' {
        push(Side::Staged, staged, (head, index), ids);
    }
    // (A submodule that is only dirty inside is not asked about, and so is
    // not here: see `git::DIFF`.)
    if not != b'.' && !(sub.first() == Some(&b'S') && sub.get(1) == Some(&b'.')) {
        push(Side::Unstaged, not, (index, disk), [ids[1], b""]);
    }
}

/// Read what `--raw -z` printed: a line for each file that is not as it was,
/// or that git would have to look into to say whether it is.
pub fn raw(text: &[u8], side: Side) -> Vec<Raw> {
    let mut parts = text.split(|b| *b == 0);
    let mut files = Vec::new();
    while let Some(line) = parts.next() {
        // `:100644 100755 ID ID M`, and then its name by itself; of a rename
        // the two it has.
        let mut words = line
            .strip_prefix(b":")
            .unwrap_or_default()
            .split(|b| *b == b' ');
        let mut word = || words.next().unwrap_or_default();
        let (modes, ids) = ((mode(word()), mode(word())), (word(), word()));
        let Some(letter) = word().first().map(|b| *b as char) else {
            continue;
        };
        let Some(path) = parts.next() else { break };
        let (was, path) = if matches!(letter, 'R' | 'C') {
            (Some(Name::new(path)), parts.next().unwrap_or_default())
        } else {
            (None, path)
        };
        files.push(Raw {
            side,
            letter,
            path: Name::new(path),
            was,
            modes,
            before: text_of(ids.0),
            after: text_of(ids.1),
            folder: false,
            clash: None,
        });
    }
    files
}

/// Read what `--numstat -z` printed: lines put in and lines taken out for
/// each file, and nothing of either for one that is not text.
pub fn numstat(text: &[u8], side: Side) -> Vec<Count> {
    let mut parts = text.split(|b| *b == 0);
    let mut counts = Vec::new();
    while let Some(line) = parts.next() {
        let mut words = line.splitn(3, |b| *b == b'\t');
        let (Some(plus), Some(minus), Some(path)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        // (A rename has its two names after it, each by itself.)
        let path = if path.is_empty() {
            let _was = parts.next();
            match parts.next() {
                Some(path) => path,
                None => break,
            }
        } else {
            path
        };
        let number = |word: &[u8]| {
            std::str::from_utf8(word)
                .ok()
                .and_then(|word| word.parse::<u32>().ok())
        };
        counts.push(Count {
            side,
            path: Name::new(path),
            plus: number(plus).unwrap_or(0),
            minus: number(minus).unwrap_or(0),
            binary: plus == b"-",
        });
    }
    counts
}

/// The first line of what a commit says, and when it was made.
pub fn commit(text: &[u8]) -> Option<(String, u64)> {
    let text = String::from_utf8_lossy(text);
    let (head, message) = text.split_once("\n\n")?;
    // `committer A B <a@example.com> 1700000000 +0100`
    let made = head
        .lines()
        .find_map(|line| line.strip_prefix("committer "))?;
    let when = made.rsplit(' ').nth(1)?.parse().ok()?;
    let subject = message
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    Some((subject.trim().to_owned(), when))
}

/// What of a commit under way there are files for in git's own folder, in
/// a few words. `has` says whether there is one, and `read` what is in it.
pub fn doing(has: impl Fn(&str) -> bool, read: impl Fn(&str) -> Option<String>) -> String {
    let number = |name: &str| read(name).and_then(|text| text.trim().parse::<u32>().ok());
    let steps = |at: Option<u32>, of: Option<u32>| match (at, of) {
        (Some(at), Some(of)) if of > 0 => format!(" {at} of {of}"),
        _ => String::new(),
    };
    if has("rebase-merge") {
        return format!(
            "rebasing{}",
            steps(number("rebase-merge/msgnum"), number("rebase-merge/end"))
        );
    }
    if has("rebase-apply") {
        let what = if has("rebase-apply/applying") {
            "applying patches"
        } else {
            "rebasing"
        };
        return format!(
            "{what}{}",
            steps(number("rebase-apply/next"), number("rebase-apply/last"))
        );
    }
    for (file, words) in [
        ("MERGE_HEAD", "merging"),
        ("CHERRY_PICK_HEAD", "cherry-picking"),
        ("REVERT_HEAD", "reverting"),
        ("BISECT_LOG", "bisecting"),
    ] {
        if has(file) {
            return words.to_owned();
        }
    }
    String::new()
}

/// The branch a rebase is of, as git keeps it: `refs/heads/fix/cart`.
pub fn rebased(name: &str) -> Option<String> {
    let name = name.trim().strip_prefix("refs/heads/")?;
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "587be6b4c3f93f93c489c0111bba5596147a26cb";
    const NONE: &str = "0000000000000000000000000000000000000000";

    #[test]
    fn a_list_of_changes_is_read_whatever_the_files_are_called() {
        let text = [
            format!("# branch.oid {ID}"),
            "# branch.head fix/cart rounding".to_owned(),
            "# branch.upstream origin/x".to_owned(),
            "# branch.ab +2 -1".to_owned(),
            format!("1 MM N... 100644 100644 100755 {ID} {NONE} a file with spaces"),
            format!("1 D. N... 100644 000000 000000 {ID} {NONE} gone\nwith a line in it"),
            format!("1 .A N... 000000 000000 100644 {NONE} {NONE} soon"),
            format!("2 R. N... 100644 100644 100644 {ID} {ID} R087 to here"),
            "from\tthere".to_owned(),
            format!("1 .M SC.. 160000 160000 160000 {ID} {ID} lib/sub"),
            format!("1 .M S.M. 160000 160000 160000 {ID} {ID} lib/dirty"),
            format!("u UU N... 100644 100644 100644 100644 {ID} {ID} {ID} both"),
            format!("u DU N... 100644 000000 100644 100644 {ID} {NONE} {ID} theirs"),
            "? new".to_owned(),
            "? 2 not a rename".to_owned(),
            "? other repo/".to_owned(),
            "x what is this".to_owned(),
            String::new(),
        ]
        .join("\0");
        let listed = status(text.as_bytes(), false);
        assert_eq!(listed.at.as_deref(), Some(ID));
        assert_eq!(listed.branch.as_deref(), Some("fix/cart rounding"));
        assert_eq!((listed.upstream, listed.ahead, listed.behind), (true, 2, 1));
        let seen: Vec<(Side, char, String)> = (listed.files.iter())
            .map(|f| (f.side, f.letter, f.path.text().into_owned()))
            .collect();
        let row = |side, letter, path: &str| (side, letter, path.to_owned());
        assert_eq!(
            seen,
            [
                row(Side::Staged, 'M', "a file with spaces"),
                row(Side::Unstaged, 'M', "a file with spaces"),
                row(Side::Staged, 'D', "gone\nwith a line in it"),
                row(Side::Unstaged, 'A', "soon"),
                row(Side::Staged, 'R', "to here"),
                row(Side::Unstaged, 'M', "lib/sub"),
                row(Side::Conflict, '!', "both"),
                row(Side::Conflict, '!', "theirs"),
                row(Side::New, 'U', "new"),
                row(Side::New, 'U', "2 not a rename"),
                row(Side::New, 'U', "other repo"),
            ]
        );
        assert_eq!(listed.files[1].modes, (0o100_644, 0o100_755));
        assert_eq!(listed.files[4].was, Some(Name::new("from\tthere")));
        assert_eq!(listed.files[5].modes.1, SUBMODULE);
        let clashes = [listed.files[6].clash, listed.files[7].clash];
        assert_eq!(
            clashes,
            [Some(Clash::BothChanged), Some(Clash::DeletedHere)]
        );
        assert!(listed.files[10].folder && !listed.files[9].folder);
    }

    #[test]
    fn what_may_have_changed_is_read_with_its_modes_and_names() {
        let text = format!(
            ":100644 100755 {ID} {NONE} M\0a b\0:100644 100644 {ID} {ID} R087\0was\0is\0\
             :100644 000000 {ID} {NONE} D\0gone\0"
        );
        let files = raw(text.as_bytes(), Side::Unstaged);
        let seen: Vec<_> = (files.iter())
            .map(|f| (f.letter, f.path.text(), f.was.as_ref().map(Name::text)))
            .collect();
        let row = |letter, path: &'static str, was: Option<&'static str>| {
            (letter, path.into(), was.map(Into::into))
        };
        assert_eq!(
            seen,
            [
                row('M', "a b", None),
                row('R', "is", Some("was")),
                row('D', "gone", None)
            ]
        );
        assert_eq!(files[0].modes, (0o100_644, 0o100_755));
        assert_eq!((&files[1].before[..], &files[0].after[..]), (ID, NONE));
        for none in ["", ":", ":100644", ":1 2 3 4 M"] {
            assert!(raw(none.as_bytes(), Side::Staged).is_empty(), "{none}");
        }
    }

    #[test]
    fn a_list_that_was_cut_off_is_read_as_far_as_it_goes() {
        let text = b"# branch.oid (initial)\0# branch.head main\0? one\0? two\0? thr";
        let all = |cut| -> Vec<String> {
            let listed = status(text, cut);
            assert_eq!((listed.at, listed.branch.as_deref()), (None, Some("main")));
            listed
                .files
                .iter()
                .map(|f| f.path.text().into_owned())
                .collect()
        };
        assert_eq!(all(false), ["one", "two"]);
        // (The last whole one may be a rename whose other name is missing.)
        assert_eq!(all(true), ["one"]);
        let detached = status(
            format!("# branch.oid {ID}\0# branch.head (detached)\0").as_bytes(),
            false,
        );
        assert_eq!((detached.at.as_deref(), detached.branch), (Some(ID), None));
        assert_eq!(status(b"", false), Listed::default());
        assert_eq!(
            status(b"1 M\x002 R. \x00u\x00#\x00\x00\x00", false).files,
            []
        );
        // Bytes that are no text.
        let odd = status(b"? caf\xe9\0", false);
        assert_eq!(odd.files[0].path.bytes(), b"caf\xe9");
    }

    #[test]
    fn counts_are_read_with_names_and_renames() {
        let text = b"30\t14\tsrc/a b.ts\0-\t-\tpic.png\x003\t3\t\0old\0new\x000\t20\tgone\0";
        let counts = numstat(text, Side::Staged);
        let seen: Vec<(String, u32, u32, bool)> = (counts.iter())
            .map(|c| (c.path.text().into_owned(), c.plus, c.minus, c.binary))
            .collect();
        assert_eq!(
            seen,
            [
                ("src/a b.ts".to_owned(), 30, 14, false),
                ("pic.png".to_owned(), 0, 0, true),
                ("new".to_owned(), 3, 3, false),
                ("gone".to_owned(), 0, 20, false),
            ]
        );
        assert!(numstat(b"3\t3\t\0old", Side::Staged).is_empty());
        assert!(numstat(b"", Side::Staged).is_empty());
    }

    #[test]
    fn a_commit_says_what_it_is_and_when() {
        let text = b"tree 1\nparent 2\nauthor A <a@example.com> 100 +0000\n\
            committer B C <b@example.com> 1700000000 -0800\ngpgsig x\n y\n\n\nWait for it\n\nmore\n";
        assert_eq!(
            commit(text),
            Some(("Wait for it".to_owned(), 1_700_000_000))
        );
        assert_eq!(commit(b"tree 1\n"), None);
        assert_eq!(commit(b"committer x\n\nsubject"), None);
    }

    #[test]
    fn what_is_under_way_is_said_in_a_few_words() {
        let with = |files: &[(&str, &str)]| {
            let files: Vec<(String, String)> = files
                .iter()
                .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
                .collect();
            let has = |name: &str| files.iter().any(|(file, _)| file == name);
            let read = |name: &str| {
                files
                    .iter()
                    .find(|(f, _)| f == name)
                    .map(|(_, t)| t.clone())
            };
            doing(has, read)
        };
        assert_eq!(with(&[]), "");
        assert_eq!(with(&[("MERGE_HEAD", "")]), "merging");
        let rebase = [
            ("rebase-merge", ""),
            ("rebase-merge/msgnum", "3\n"),
            ("rebase-merge/end", "7\n"),
        ];
        assert_eq!(with(&rebase), "rebasing 3 of 7");
        assert_eq!(with(&rebase[..1]), "rebasing");
        assert_eq!(
            with(&[("rebase-apply", ""), ("rebase-apply/applying", "")]),
            "applying patches"
        );
        // (One stopped in the middle of a rebase is the rebase's.)
        assert_eq!(
            with(&[("CHERRY_PICK_HEAD", ""), ("rebase-merge", "")]),
            "rebasing"
        );
        assert_eq!(
            rebased("refs/heads/fix/cart\n").as_deref(),
            Some("fix/cart")
        );
        assert_eq!(rebased("detached HEAD"), None);
    }
}
