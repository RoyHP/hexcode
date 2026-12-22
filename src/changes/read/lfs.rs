//! Files that git-lfs keeps: what is in the repository in the place of each
//! is a note of a few lines that says how long the file is and what its
//! bytes come to.
//!
//! Git-lfs is not run (see `git`), and so git compares the note with the
//! file as if it were all there is to it: every such file whose time is not
//! the one git remembers is changed to it, from three lines into however
//! many it has. So each is held to its note here, and what is said of it is
//! how long it was and is.

use super::*;
use std::os::raw::{c_int, c_uint, c_void};

/// How a note begins.
pub(super) const BEGINS: &[u8] = b"version https://git-lfs.github.com/spec/v1\n";
/// No note is as long as this.
const NOTE_MOST: u64 = 1024;
/// How much is read of what says which files go through what.
const ATTRIBUTES_MOST: u64 = 1024 * 1024;

/// What stands for a file: its length, and its SHA-256.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Note {
    size: u64,
    hash: [u8; 32],
}

impl Note {
    fn read(text: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(text.strip_prefix(BEGINS)?).ok()?;
        let line = |name: &str| text.lines().find_map(|line| line.strip_prefix(name));
        let hash = protocol::from_hex(line("oid sha256:")?)?;
        Some(Self {
            size: line("size ")?.parse().ok()?,
            hash: hash.try_into().ok()?,
        })
    }
}

/// Room for what CommonCrypto keeps while it adds up (`CC_SHA256_CTX`: two
/// counts, eight words of state, sixteen of the block, a length).
#[repr(C, align(8))]
struct Sum([u32; 32]);

// The system's own (CommonCrypto, in libSystem, which every program has).
unsafe extern "C" {
    fn CC_SHA256_Init(sum: *mut Sum) -> c_int;
    fn CC_SHA256_Update(sum: *mut Sum, bytes: *const c_void, long: c_uint) -> c_int;
    fn CC_SHA256_Final(out: *mut u8, sum: *mut Sum) -> c_int;
}

fn sha256(mut from: impl Read, limit: &Limit) -> Option<[u8; 32]> {
    let mut sum = Sum([0; 32]);
    let mut piece = vec![0u8; 256 * 1024];
    let mut out = [0u8; 32];
    // SAFETY: `sum` is as large as what is kept in it, and is begun before
    // it is added to; the piece is as long as is said; and the result is 32
    // bytes.
    unsafe {
        CC_SHA256_Init(&mut sum);
        loop {
            let read = from.read(&mut piece).ok()?;
            if read == 0 {
                break;
            }
            if limit.over() {
                return None;
            }
            CC_SHA256_Update(&mut sum, piece.as_ptr().cast(), read as c_uint);
        }
        CC_SHA256_Final(out.as_mut_ptr(), &mut sum);
    }
    Some(out)
}

/// Whether git-lfs may keep files of a repository: it has a folder of its
/// own in it, or its name is in what says which files go through what. (In
/// the two places where that nearly always is. A repository that has it
/// elsewhere and in which git-lfs was never used is found out by its first
/// file that has a note.)
pub(super) fn may_be_in(at: &Whereabouts) -> bool {
    let named = |folder: &Path, file: &str| {
        let read =
            Inside::open(folder).and_then(|folder| folder.read(&Name::new(file), ATTRIBUTES_MOST));
        read.is_ok_and(|(text, _)| find(&text, b"lfs").is_some())
    };
    at.common.join("lfs").is_dir()
        || named(&at.top, ".gitattributes")
        || named(&at.common, "info/attributes")
}

/// Something the repository has: how long it is, and the note it is, if it
/// is one.
#[derive(Clone, Copy, Debug)]
struct Blob {
    size: u64,
    note: Option<Note>,
}

type Blobs = HashMap<String, Blob>;

/// Whether an id is of anything: of no file, it is all zeros.
fn is_one(id: &str) -> bool {
    id.len() >= 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) && id.bytes().any(|b| b != b'0')
}

/// What the repository has by the ids that some changes have.
fn blobs<'a>(repo: &Repo, raws: impl Iterator<Item = &'a Raw>, limit: &Limit) -> Blobs {
    let ids: HashSet<&str> = raws
        .flat_map(|raw| [raw.before.as_str(), raw.after.as_str()])
        .filter(|id| is_one(id))
        .collect();
    if ids.is_empty() {
        return Blobs::new();
    }
    let ask = |how: &str, ids: &[&str]| {
        let args = ["cat-file", how].map(OsStr::new);
        let input: Vec<u8> = ids
            .iter()
            .flat_map(|id| [id.as_bytes(), b"\n"].concat())
            .collect();
        repo.run(&args, Some(&input), LIST_MOST, limit)
            .and_then(git::Ran::whole)
            .unwrap_or_default()
    };
    // `ID blob SIZE`.
    let head = |line: &[u8]| -> Option<(String, u64)> {
        let line = String::from_utf8_lossy(line);
        let (id, rest) = line.split_once(' ')?;
        Some((id.to_owned(), rest.strip_prefix("blob ")?.parse().ok()?))
    };
    let ids: Vec<&str> = ids.into_iter().collect();
    let mut found = Blobs::new();
    for line in ask("--batch-check", &ids).split(|b| *b == b'\n') {
        if let Some((id, size)) = head(line) {
            found.insert(id, Blob { size, note: None });
        }
    }
    // (Only what is short enough to be a note is read.)
    let short: Vec<String> = (found.iter())
        .filter(|(_, blob)| blob.size < NOTE_MOST)
        .map(|(id, _)| id.clone())
        .collect();
    if short.is_empty() {
        return found;
    }
    let short: Vec<&str> = short.iter().map(String::as_str).collect();
    let text = ask("--batch", &short);
    let mut rest = &text[..];
    // Each after its line, and the end of a line after it.
    while let Some(end) = rest.iter().position(|b| *b == b'\n') {
        let Some((id, size)) = head(&rest[..end]) else {
            break;
        };
        let body = end + 1..end + 1 + size as usize;
        let Some(body) = rest.get(body) else { break };
        if let Some(blob) = found.get_mut(&id) {
            blob.note = Note::read(body);
        }
        rest = rest.get(end + 2 + size as usize..).unwrap_or_default();
    }
    found
}

/// How a file that goes through git-lfs has changed, and how long it was and
/// is.
struct Stand {
    kept: Kept,
    sizes: (Option<u64>, Option<u64>),
}

/// Work that out for one. None for one that git-lfs does not keep, whatever
/// it is set to go through: that is as git says. `left` is how much may
/// still be read of files.
fn stand(repo: &Repo, raw: &Raw, blobs: &Blobs, left: &mut u64, limit: &Limit) -> Option<Stand> {
    let size = |blob: Option<&Blob>| blob.map(|b| b.note.map_or(b.size, |note| note.size));
    let before = blobs.get(&raw.before).filter(|_| raw.letter != 'A');
    let note = before.and_then(|blob| blob.note);
    match (raw.side, raw.letter) {
        (Side::Staged, 'M' | 'A' | 'D' | 'R' | 'C') => {
            // (Of a rename with nothing else changed, both are the same.)
            let after = blobs.get(&raw.after).filter(|_| raw.letter != 'D');
            let to = after.and_then(|blob| blob.note);
            if note.is_none() && to.is_none() {
                return None;
            }
            let kept = if note == to {
                Kept::Same
            } else {
                Kept::Changed
            };
            Some(Stand {
                kept,
                sizes: (size(before), size(after)),
            })
        }
        (Side::Unstaged, 'D') => note.map(|note| Stand {
            kept: Kept::Changed,
            sizes: (Some(note.size), None),
        }),
        (Side::Unstaged, 'M' | 'A') => {
            if note.is_none() && !repo.git.has_lfs {
                return None;
            }
            let disk = repo.inside.file(&raw.path).ok();
            let long = disk.as_ref().map(|(_, stat)| stat.size);
            let there = disk.filter(|(_, stat)| !stat.away);
            let Some(note) = note else {
                // (Nothing is kept as nothing.)
                let kept = match before {
                    Some(blob) if blob.size > 0 => Kept::Unkept,
                    _ => Kept::Changed,
                };
                return Some(Stand {
                    kept,
                    sizes: (size(before), long),
                });
            };
            // On the disk it is the file; or the note itself, where nobody
            // had git-lfs put the file there.
            let own = there.and_then(|(mut file, stat)| {
                if stat.size < NOTE_MOST {
                    let mut text = Vec::new();
                    file.by_ref().take(NOTE_MOST).read_to_end(&mut text).ok()?;
                    return Some(Note::read(&text).unwrap_or(Note {
                        size: text.len() as u64,
                        hash: sha256(&text[..], limit)?,
                    }));
                }
                if stat.size != note.size || stat.size > *left {
                    return None;
                }
                *left -= stat.size;
                let hash = sha256(file, limit)?;
                Some(Note {
                    size: stat.size,
                    hash,
                })
            });
            Some(Stand {
                kept: if own == Some(note) {
                    Kept::Same
                } else {
                    Kept::Changed
                },
                sizes: (Some(note.size), own.map(|own| own.size).or(long)),
            })
        }
        _ => None,
    }
}

/// Those files that git would look into to say whether they have changed, and
/// has not said so of: they are as they were committed, and go through
/// git-lfs. (Where they were committed without it, git run with it says
/// that they have changed.)
fn looked_into(repo: &Repo, files: &[Raw], limit: &Limit) -> Vec<Raw> {
    let args = [
        "diff-files",
        "--raw",
        "-z",
        "--no-abbrev",
        "--diff-filter=M",
        "--ignore-submodules=dirty",
    ];
    let Ok(ran) = repo.run_here(&args, LIST_MOST, limit) else {
        return Vec::new();
    };
    let listed: HashSet<&Name> = (files.iter())
        .filter(|raw| raw.side == Side::Unstaged)
        .map(|raw| &raw.path)
        .collect();
    let mut found: Vec<Raw> = porcelain::raw(&ran.out, Side::Unstaged)
        .into_iter()
        .filter_map(|raw| {
            let path = repo.part(raw.path.clone())?;
            (!listed.contains(&path)).then_some(Raw { path, ..raw })
        })
        .take(FILTERED_MOST)
        .collect();
    let through = filters_of(repo, found.iter().map(|raw| &raw.path), limit);
    found.retain(|raw| through.lfs.contains(&raw.path));
    found
}

/// See to the files that git-lfs keeps, or would. One that is what the
/// repository says it is, is not in the list; one that was committed without
/// git-lfs is, if git has to look into it. Returns which of those in the
/// list are said to be kept by it.
pub(super) fn see_to(
    repo: &Repo,
    files: &mut Vec<Raw>,
    through: &Through,
    limit: &Limit,
) -> HashSet<(Side, Name)> {
    let mut kept = HashSet::new();
    let others = if repo.lfs && repo.git.has_lfs {
        looked_into(repo, files, limit)
    } else {
        Vec::new()
    };
    if through.lfs.is_empty() && others.is_empty() {
        return kept;
    }
    let of_it = |raw: &&Raw| {
        matches!(raw.side, Side::Staged | Side::Unstaged) && through.lfs.contains(&raw.path)
    };
    let blobs = blobs(repo, files.iter().filter(of_it).chain(&others), limit);
    let mut left = LFS_BYTES;
    files.retain(|raw| {
        if !of_it(&raw) {
            return true;
        }
        let Some(stand) = stand(repo, raw, &blobs, &mut left, limit) else {
            return true;
        };
        let as_it_was = raw.side == Side::Unstaged
            && stand.kept == Kept::Same
            && raw.letter == 'M'
            && raw.modes.0 == raw.modes.1;
        if !as_it_was {
            kept.insert((raw.side, raw.path.clone()));
        }
        !as_it_was
    });
    for raw in others {
        let stand = stand(repo, &raw, &blobs, &mut left, limit);
        if stand.is_none_or(|stand| stand.kept != Kept::Unkept) {
            continue;
        }
        // (Where git would have had it: by its name, before what is new or
        // in conflict.)
        let at = files.iter().position(|other| {
            !matches!(other.side, Side::Staged | Side::Unstaged) || other.path > raw.path
        });
        kept.insert((raw.side, raw.path.clone()));
        files.insert(at.unwrap_or(files.len()), raw);
    }
    kept
}

/// What there is to say of one file's change, if git-lfs keeps it.
pub(super) fn diff(
    repo: &Repo,
    path: &Name,
    was: Option<&Name>,
    side: Side,
    limit: &Limit,
) -> Option<Diff> {
    if !matches!(side, Side::Staged | Side::Unstaged)
        || !filters_of(repo, [path], limit).lfs.contains(path)
    {
        return None;
    }
    let (now_at, was_at) = (repo.whole(path), was.map(|was| repo.whole(was)));
    let mut args: Vec<&OsStr> = match side {
        Side::Staged => ["diff-index", "--cached"].map(OsStr::new).to_vec(),
        _ => vec![OsStr::new("diff-files")],
    };
    args.extend(["--raw", "-z", "--no-abbrev", "-M"].map(OsStr::new));
    if side == Side::Staged {
        args.push(OsStr::new(repo.base_now(limit)));
    }
    args.push(OsStr::new("--"));
    args.push(git::arg(&now_at));
    args.extend(was_at.as_ref().map(git::arg));
    let ran = repo.run(&args, None, LIST_MOST, limit).ok()?;
    let mut found = porcelain::raw(&ran.out, side).into_iter();
    let raw = found.find(|raw| raw.path == now_at)?;
    let raw = Raw {
        path: path.clone(),
        ..raw
    };
    let blobs = blobs(repo, std::iter::once(&raw), limit);
    let mut left = LFS_BYTES;
    let stand = stand(repo, &raw, &blobs, &mut left, limit)?;
    Some(Diff {
        lfs: Some(stand.kept),
        sizes: stand.sizes,
        ..Diff::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::testing::limit;

    #[test]
    fn the_sum_of_a_file_is_the_one_everybody_gets() {
        let sum = |bytes: &[u8]| protocol::to_hex(&sha256(bytes, &limit()).unwrap());
        assert_eq!(
            sum(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sum(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sum(&vec![b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn what_stands_for_a_file_is_told_from_other_text() {
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let text =
            format!("version https://git-lfs.github.com/spec/v1\noid sha256:{hash}\nsize 3\n");
        let note = Note::read(text.as_bytes()).unwrap();
        assert_eq!(
            (note.size, protocol::to_hex(&note.hash).as_str()),
            (3, hash)
        );
        assert!(Note::read(b"version 2\n").is_none());
        assert!(Note::read(text.replace("size 3", "size x").as_bytes()).is_none());
        assert!(Note::read(text.replace("ba78", "zz").as_bytes()).is_none());
    }
}
