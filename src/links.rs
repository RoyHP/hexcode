//! Links in a terminal: which text is one, where it goes, and what a click
//! on it means.
//!
//! Everything here works on plain data, so it can be tested without a
//! terminal. What is on screen may have come from anywhere, another
//! machine included, and is treated as untrusted: only `http`, `https` and
//! `mailto` targets that pass [`valid_target`] are ever links.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::session::{char_cells, text_cells};

/// The longest target that is still a link, in bytes.
pub const MAX_TARGET: usize = 2048;
/// How far the pointer may travel between press and release, in points,
/// for the two still to be a click.
pub const CLICK_SLOP: f32 = 4.0;
/// A press this soon after a click, in the same place, is the second of a
/// double click.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// How many rows of one link or one wrapped line are followed each way.
const MAX_ROWS: usize = 64;

/// What the second cell of a wide character holds in a [`Row`].
pub const SPACER: char = '\0';

/// One row of a terminal as the link finder reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// One character per cell: a space where the cell is blank, [`SPACER`]
    /// in the second cell of a wide character.
    pub cells: Vec<char>,
    /// The terminal wrapped this row onto the next one itself.
    pub wrapped: bool,
}

/// The cells of one row that belong to a link: columns `start..end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub row: u16,
    pub start: u16,
    pub end: u16,
}

impl Span {
    pub fn contains(&self, row: u16, col: u16) -> bool {
        self.row == row && (self.start..self.end).contains(&col)
    }
}

/// A link on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Where a click goes. Always passes [`valid_target`].
    pub target: String,
    /// Its cells, top row first.
    pub spans: Vec<Span>,
    /// The text those cells show.
    pub shown: String,
}

impl Link {
    /// Whether the text shown is something other than the target, so that
    /// the target has to be shown as well.
    pub fn masked(&self) -> bool {
        self.file().is_none()
            && crate::pictures::from_target(&self.target).is_none()
            && self.shown.trim() != self.target
    }

    /// The file this is a link to, if it is one to a file and not to a
    /// web or mail address.
    pub fn file(&self) -> Option<FileTarget> {
        FileTarget::from_target(&self.target)
    }
}

/// Whether a character can be part of a URL written out in text. ASCII
/// only: other characters in a real URL are percent-escaped, and text in
/// other scripts often follows a URL with no space between.
fn url_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%{}".contains(c)
}

/// The length of `http://` or `https://` at the start of `text`, if it
/// starts with one.
fn scheme_len(text: &[char]) -> Option<usize> {
    ["https://", "http://"].into_iter().find_map(|scheme| {
        let found = text.len() >= scheme.len()
            && scheme
                .chars()
                .zip(text)
                .all(|(a, b)| a == b.to_ascii_lowercase());
        found.then_some(scheme.len())
    })
}

/// Whether `text` begins a web address written without its scheme, as
/// people write them: `www.` and then a name with at least one more dot
/// in it and letters after the last (`www.example.org`, not `www.x` or
/// `www...`). `before` is the character ahead of it, if any: it has to be
/// where an address can begin, not inside a word, a path, an address of
/// another kind or a longer name.
fn bare_www(before: Option<char>, text: &[char]) -> bool {
    if before.is_some_and(|c| c.is_ascii_alphanumeric() || "./@-_:=%~+&?#\\".contains(c)) {
        return false;
    }
    let starts = text.len() > 4
        && "www."
            .chars()
            .zip(text)
            .all(|(a, b)| a == b.to_ascii_lowercase());
    if !starts {
        return false;
    }
    let host: String = text[4..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == '-' || **c == '.')
        .collect();
    let host = host.trim_end_matches('.');
    let mut labels = host.split('.');
    let Some(last) = labels.next_back() else {
        return false;
    };
    let named = labels.clone().count() >= 1 && labels.all(|label| !label.is_empty());
    named && last.len() >= 2 && last.chars().all(|c| c.is_ascii_alphabetic())
}

/// How much of a run of URL characters is the URL, once punctuation that
/// only follows it is taken off: sentence punctuation, and a closing
/// bracket or quote that has no opener inside the URL.
fn trimmed_len(url: &[char]) -> usize {
    let mut end = url.len();
    while let Some(&last) = url[..end].last() {
        let count = |c: char| url[..end].iter().filter(|x| **x == c).count();
        let extra = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '*' => true,
            ')' => count(')') > count('('),
            ']' => count(']') > count('['),
            '}' => count('}') > count('{'),
            '\'' => count('\'') % 2 == 1,
            _ => false,
        };
        if !extra {
            break;
        }
        end -= 1;
    }
    end
}

/// Characters that never appear in a target: ones that cannot be seen or
/// that change how the text around them reads.
fn hidden_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFFF
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

/// The rest of `text` after a scheme, compared without regard to case.
fn after_scheme<'a>(text: &'a str, scheme: &str) -> Option<&'a str> {
    let head = text.get(..scheme.len())?;
    head.eq_ignore_ascii_case(scheme)
        .then(|| &text[scheme.len()..])
}

/// Whether the part of an `http` URL between `//` and the path names a
/// host: a name or address in plain ASCII, with an optional port. A user
/// name before the host is refused, since it reads like a host itself.
fn valid_authority(authority: &str) -> bool {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        // An IPv6 address in brackets.
        let Some((address, after)) = rest.split_once(']') else {
            return false;
        };
        let port = match after.strip_prefix(':') {
            Some(port) => port,
            None if after.is_empty() => "",
            None => return false,
        };
        let ok = !address.is_empty()
            && address
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.');
        if !ok {
            return false;
        }
        (address, port)
    } else {
        let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
        let ok = host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_')
            && host.starts_with(|c: char| c.is_ascii_alphanumeric());
        if !ok {
            return false;
        }
        (host, port)
    };
    !host.is_empty() && port.len() <= 5 && port.chars().all(|c| c.is_ascii_digit())
}

/// Whether a target may be opened: an `http` or `https` URL with a host,
/// or a `mailto` address; no longer than [`MAX_TARGET`]; with no spaces,
/// control characters or characters that hide.
pub fn valid_target(target: &str) -> bool {
    if target.is_empty() || target.len() > MAX_TARGET {
        return false;
    }
    let bad =
        |c: char| c.is_control() || c.is_whitespace() || hidden_char(c) || "\\\"<>`".contains(c);
    if target.chars().any(bad) {
        return false;
    }
    if let Some(address) = after_scheme(target, "mailto:") {
        return !address.is_empty() && target.is_ascii();
    }
    let Some(rest) = after_scheme(target, "https://").or_else(|| after_scheme(target, "http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    valid_authority(authority)
}

/// How much of a target, from its start, says whose it is: the scheme and
/// host of a web address, the address of a `mailto`.
fn site_len(target: &str) -> usize {
    match target.find("://") {
        Some(at) => {
            let rest = &target[at + 3..];
            at + 3 + rest.find(['/', '?', '#']).unwrap_or(rest.len())
        }
        None => target.find('?').unwrap_or(target.len()),
    }
}

/// A target as it is shown in `room` cells: whole if it fits, and
/// otherwise cut with an ellipsis so that whose it is can still be read.
/// The path gives way first. A host too long to show keeps its end, which
/// is the part that says who it belongs to.
pub fn note(target: &str, room: usize) -> String {
    if text_cells(target) <= room {
        return target.to_owned();
    }
    let (site, rest) = target.split_at(site_len(target));
    let site_cells = text_cells(site);
    if site_cells < room {
        let mut kept = site.to_owned();
        let mut used = site_cells + 1;
        for c in rest.chars() {
            used += usize::from(char_cells(c));
            if used > room {
                break;
            }
            kept.push(c);
        }
        return format!("{kept}\u{2026}");
    }
    let skip = site.chars().count().saturating_sub(room.saturating_sub(1));
    let tail: String = site.chars().skip(skip).collect();
    format!("\u{2026}{tail}")
}

// ---- copying -----------------------------------------------------------

/// What a right click in a terminal comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copying {
    Text(String),
    /// It was on a path of which something may be missing on the screen: nothing is
    /// copied, and that is said.
    CutOff,
}

/// What a right click on a link copies: a web address as it is, the address of a
/// `mailto`, and the whole path of a file. Nothing that would not be seen for what
/// it is where it is pasted.
pub fn copied(target: &str) -> Option<Copying> {
    let copied = if let Some(file) = FileTarget::from_target(target) {
        tidy(&file.path)?
    } else if let Some(path) = crate::pictures::from_target(target) {
        let path = crate::pictures::placed(path).0;
        if crate::pictures::gaps::any(path) {
            return Some(Copying::CutOff);
        }
        path.to_owned()
    } else if let Some(to) = after_scheme(target, "mailto:") {
        let to = crate::reading::unescaped(to.split('?').next()?)?;
        // (A program may have declared anything at all to be one.)
        to.split(',').all(mail_address).then_some(to)?
    } else {
        target.to_owned()
    };
    plain_text(&copied).then_some(Copying::Text(copied))
}

/// A path that was put together of a folder and what was written, without the
/// `./` there may be in between.
pub fn tidy(path: &Path) -> Option<String> {
    let path: PathBuf = path.components().collect();
    path.to_str().map(str::to_owned)
}

/// The path in a link a program declared to a file (`file:///etc/hosts`), on
/// whatever machine that is. Such a link is not to be opened (see
/// [`valid_target`]); its path can be copied. Not one with something in it that a
/// shell would run: nobody has seen that before it is pasted.
pub fn declared_path(target: &str) -> Option<String> {
    let rest = after_scheme(target, "file://")?;
    let path = rest.get(rest.find('/')?..)?.split(['?', '#']).next()?;
    crate::reading::unescaped(path).filter(|path| {
        plain_text(path) && !path.contains(['`', '$', ';', '|', '&', '<', '>', '\\'])
    })
}

/// Whether there is something in it, and nothing that does not show, or that ends a
/// line. (The narrow space in the name of a screen shot is as good as any other.)
fn plain_text(text: &str) -> bool {
    let bad = |c: char| c.is_control() || hidden_char(c) || matches!(c, '\u{2028}' | '\u{2029}');
    !text.is_empty() && !text.chars().any(bad)
}

fn mail_address(text: &str) -> bool {
    let within = |c: char, more: &str| c.is_ascii_alphanumeric() || more.contains(c);
    text.split_once('@').is_some_and(|(name, host)| {
        !name.is_empty()
            && name.chars().all(|c| within(c, "._%+-"))
            && host.starts_with(|c: char| c.is_ascii_alphanumeric())
            && host.chars().all(|c| within(c, ".-"))
    })
}

/// What was copied, in `room` cells. What is left out is left out of the middle, so
/// that both ends are seen: of an address all that says whose it is, and of a path
/// most of its end, which says what file it is.
pub fn copied_note(copied: &str, room: usize) -> String {
    if text_cells(copied) <= room {
        return copied.to_owned();
    }
    let site = match copied.contains("://") {
        true => text_cells(&copied[..site_len(copied)]),
        false => 0,
    };
    let head = match site {
        0 => room / 3,
        site => site.max(room / 2),
    };
    if head + room / 4 >= room {
        // (A host there is no room for keeps its end.)
        return note(copied, room);
    }
    let fits = |chars: &mut dyn Iterator<Item = char>, room: usize| {
        let mut used = 0;
        let within = |c: &char| {
            used += usize::from(char_cells(*c));
            used <= room
        };
        chars.take_while(within).count()
    };
    let first = fits(&mut copied.chars(), head);
    let last = fits(&mut copied.chars().rev(), room - 1 - head);
    let chars = copied.chars().count();
    let first: String = copied.chars().take(first).collect();
    let last: String = copied.chars().skip(chars - last).collect();
    format!("{first}\u{2026}{last}")
}

/// How near to the right edge a program's text comes that it breaks there, and how
/// many rows above and below are looked at to see that none goes further.
const MARGIN: usize = 4;
const NEAR: usize = 20;
/// Stands in a line where it cannot be told whether a word goes on in the next row.
/// (No character of a terminal's text is this one.)
const UNSURE: char = '\u{1}';

/// What is written at a cell that is worth copying though it is no link: an address
/// of any kind (`ssh://studio/work`, `git@example.com:shop/web.git`,
/// `localhost:8080/cart`, `dana@example.com`), or what has the look of a path. All
/// of it or nothing: a path is followed over rows the terminal wrapped, and over
/// those a program broke it at, as it does with one that is longer than its lines.
/// Where some of one is missing, or it cannot be told, it is cut off.
///
/// `read` gives the rows the terminal has kept.
pub fn find_written(
    row: usize,
    col: usize,
    mut read: impl FnMut(usize) -> Option<Row>,
) -> Option<Copying> {
    let (line, pointer) = whole_line(row, col, &mut read)?;
    match address_at(&line, pointer).or_else(|| path_at(&line, pointer))? {
        Copying::Text(path) => plain_text(&path).then_some(Copying::Text(path)),
        Copying::CutOff => Some(Copying::CutOff),
    }
}

/// The row a cell is in as text, with the rows it goes on from and on in, and where
/// in that the cell is.
fn whole_line(
    row: usize,
    col: usize,
    read: &mut impl FnMut(usize) -> Option<Row>,
) -> Option<(Vec<char>, usize)> {
    let mut rows = VecDeque::from([(row, read(row)?)]);
    // How each of the rows goes on in the one after it.
    let mut joins: VecDeque<Join> = VecDeque::new();
    while rows.len() < MAX_ROWS && joins.front() != Some(&Join::Unsure) {
        let (first, here) = rows.front()?;
        let above = first.checked_sub(1);
        let Some(before) = above.and_then(&mut *read) else {
            break;
        };
        let join = join(first - 1, &before, here, read);
        if join == Join::Apart {
            break;
        }
        let first = first - 1;
        joins.push_front(join);
        rows.push_front((first, before));
    }
    let over = rows.len();
    while rows.len() < 2 * MAX_ROWS && (rows.len() == over || joins.back() != Some(&Join::Unsure)) {
        let (last, here) = rows.back()?;
        let (last, wrapped) = (*last, here.wrapped);
        let Some(below) = read(last + 1) else {
            // If it goes on where it cannot be read, what is seen of it may not be
            // all of it.
            if wrapped {
                return None;
            }
            break;
        };
        let join = join(last, here, &below, read);
        if join == Join::Apart {
            break;
        }
        joins.push_back(join);
        rows.push_back((last + 1, below));
    }
    let mut line = Vec::new();
    let mut pointer = None;
    for (at, (number, text)) in rows.iter().enumerate() {
        let (before, after) = (at.checked_sub(1).map(|at| joins[at]), joins.get(at));
        // (What is beside the word that was broken is no part of it.)
        let from = match before {
            Some(Join::Broken | Join::Unsure) => indent(text)?,
            _ => 0,
        };
        let to = match after {
            Some(Join::Broken | Join::Unsure) => edge(text)? + 1,
            _ => text.cells.len(),
        };
        for (at, c) in text.cells.iter().enumerate().take(to).skip(from) {
            if (*number, at) == (row, col) {
                pointer = (*c != SPACER).then_some(line.len());
            }
            if *c != SPACER {
                line.push(*c);
            }
        }
        if after == Some(&Join::Unsure) {
            line.push(UNSURE);
        }
    }
    Some((line, pointer?))
}

fn indent(row: &Row) -> Option<usize> {
    row.cells.iter().position(|c| *c != ' ')
}

/// The last cell of a row with something in it.
fn edge(row: &Row) -> Option<usize> {
    row.cells.iter().rposition(|c| *c != ' ')
}

/// How a row goes on in the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    Apart,
    Wrapped,
    /// In the middle of a word.
    Broken,
    /// It may, or it is two words that only stand so.
    Unsure,
}

/// Whether a row goes on in the next. The terminal says so of one it wrapped. A
/// program breaks a word that is longer than its lines are at their end, and no
/// other: one that is not is put in the next row whole. So two parts may be one word
/// if the first ends where the program's text does, and both are more than a line of
/// that together; and they are, unless they look like two.
fn join(
    number: usize,
    above: &Row,
    below: &Row,
    read: &mut impl FnMut(usize) -> Option<Row>,
) -> Join {
    if above.wrapped {
        return Join::Wrapped;
    }
    let (Some(edge), Some(indent)) = (edge(above), indent(below)) else {
        return Join::Apart;
    };
    let cols = above.cells.len();
    let of_a_path = |c: char| path_char(c) || url_char(c) || c == SPACER;
    if edge + 1 + MARGIN < cols
        || edge <= indent
        || !of_a_path(above.cells[edge])
        || !of_a_path(below.cells[indent])
    {
        return Join::Apart;
    }
    let word = |c: &&char| **c != ' ';
    let first = above.cells[..=edge].iter().rev().take_while(word).count();
    let second = below.cells[indent..].iter().take_while(word).count();
    let line = edge + 1 - indent;
    if first > line || second > line || first + second <= line {
        return Join::Apart;
    }
    let text = |cells: &[char]| -> String { cells.iter().filter(|c| **c != SPACER).collect() };
    let first = text(&above.cells[edge + 1 - first..=edge]);
    let second = text(&below.cells[indent..indent + second]);
    // (A line across the window is no word; the beginning of a path may be all there
    // was room for.)
    let begun = ["/", "~", "~/", ".", "./", "..", "../"].contains(&first.as_str());
    if !first.contains(char::is_alphanumeric) && !begun {
        return Join::Apart;
    }
    // (The text goes further than this row does, elsewhere. A frame is no text.)
    let mut further = |at: usize| {
        let row = read(at)?;
        let edge = self::edge(&row)?;
        (path_char(row.cells[edge]) || url_char(row.cells[edge])).then_some(edge)
    };
    let mut near = (number.saturating_sub(NEAR)..number).chain(number + 1..number + NEAR);
    if edge + 1 < cols && near.any(|at| further(at).is_some_and(|other| other > edge)) {
        return Join::Apart;
    }
    // One that begins as paths and addresses do, a word like any other under one that
    // fills its row, or a file's name that has its ending already.
    let begins = second.starts_with(['/', '~']) || second.starts_with("./");
    let begins = begins || second.starts_with("../") || second.contains("://");
    // (Or in the folder the first is in: two of a list.)
    let folder = |path: &str| path.split_once('/').map(|(name, _)| name.to_owned());
    let alike =
        folder(&second).is_some_and(|name| !name.is_empty() && folder(&first) == Some(name));
    let plain = !second.contains(|c: char| "/.-_".contains(c) || c.is_ascii_digit());
    if begins || alike || plain || ended(&first) {
        return Join::Unsure;
    }
    Join::Broken
}

/// Whether a path ends as the name of a file does, or with a place in one.
fn ended(path: &str) -> bool {
    let mut path = path.trim_end_matches(|c: char| !c.is_alphanumeric());
    while let Some((before, place)) = path.rsplit_once(':')
        && !place.is_empty()
        && place.chars().all(|c| c.is_ascii_digit())
    {
        path = before;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(_, ending)| {
        (1..=8).contains(&ending.len())
            && ending.starts_with(|c: char| c.is_ascii_alphabetic())
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// An address at a character of a line that is not one a link is made of.
fn address_at(line: &[char], pointer: usize) -> Option<Copying> {
    let run = |of: fn(char) -> bool| {
        let from = line[..pointer].iter().rposition(|c| !of(*c));
        let to = line[pointer..].iter().position(|c| !of(*c));
        let from = from.map_or(0, |at| at + 1);
        let to = to.map_or(line.len(), |to| pointer + to);
        (to - from <= MAX_TARGET).then_some((from, to))
    };
    // (What follows it, if it is not the end of the line, is no part of it.)
    let cut = |at: Option<usize>| {
        let beside = at.and_then(|at| line.get(at));
        beside.is_some_and(|c| [UNSURE, '\u{fffd}', '\u{2026}'].contains(c))
    };
    // (And whether some of it may be missing.)
    let whole = |from: usize, to: usize| {
        let to = from + trimmed_len(&line[from..to]);
        let part = cut(Some(to)) || cut(from.checked_sub(1));
        let text = || line[from..to].iter().collect::<String>();
        (from..to).contains(&pointer).then(|| (text(), part))
    };
    let copying = |address: String, part: bool| match part {
        true => Copying::CutOff,
        false => Copying::Text(address),
    };
    // With its scheme: `ssh://studio/work`.
    let (from, to) = run(url_char)?;
    let scheme = (from..to).find_map(|at| {
        let name = |c: &&char| c.is_ascii_alphanumeric() || "+-.".contains(**c);
        let slashes = line[at..to].starts_with(&[':', '/', '/']);
        let scheme = slashes.then(|| line[from..at].iter().rev().take_while(name).count())?;
        (scheme > 1 && line[at - scheme].is_ascii_alphabetic()).then_some(at - scheme)
    });
    if let Some(begins) = scheme.filter(|begins| *begins <= pointer) {
        let (address, part) = whole(begins, to)?;
        let address = match after_scheme(&address, "file://") {
            Some(_) => declared_path(&address)?,
            None => address,
        };
        return Some(copying(address, part));
    }
    // Of a machine: `localhost:8080/cart`, `10.0.0.7:3000`, `example.com:8080`.
    let begins = from
        + line[from..to]
            .iter()
            .take_while(|c| "([{".contains(**c))
            .count();
    if let Some((address, part)) = whole(begins, to)
        && let Some((host, rest)) = address.split_once(':')
    {
        const NAMES: [&str; 7] = [".com", ".org", ".net", ".io", ".dev", ".local", ".internal"];
        let port = rest.chars().take_while(char::is_ascii_digit).count();
        let path = rest[port..].starts_with('/');
        let known = host == "localhost"
            || host.parse::<std::net::Ipv4Addr>().is_ok()
            || NAMES.iter().any(|name| host.ends_with(name)) && valid_authority(host);
        let named = host.contains('.') && valid_authority(host);
        let end = path || port == rest.len();
        if (2..=5).contains(&port) && (known && end || named && path) {
            return Some(copying(address, part));
        }
    }
    // With a user: `git@example.com:shop/web.git`, `dana@example.com`. (A shell's
    // prompt ends with a sign of its own.)
    let (from, to) = run(path_char)?;
    let (address, part) = whole(from, to)?;
    let address = address.trim_end_matches(['$', '%', '#']);
    let (user, rest) = address.split_once('@')?;
    let (host, path) = rest.split_once(':').unwrap_or((rest, ""));
    let named = host.contains(|c: char| c.is_ascii_alphabetic())
        && (host.contains('.') || path.contains('/'));
    let mail = named && mail_address(&format!("{user}@{host}"));
    let all = path.is_empty() == !rest.contains(':');
    (mail && all).then(|| copying(address.to_owned(), part))
}

/// What has the look of a path at a character of a line, without the place in the
/// file after it.
fn path_at(line: &[char], pointer: usize) -> Option<Copying> {
    let (mut start, mut end) = path_run(line, pointer)?;
    let (from, to) = (start, end);
    while end > start && ".:#$%".contains(line[end - 1]) {
        end -= 1;
    }
    // (A file is mentioned with an "@" before it; a package has one in its name.)
    let run: String = line[start..end].iter().collect();
    if let Some(name) = run.strip_prefix('@')
        && (ended(name.split(':').next()?) || name.ends_with('/') || name.contains("#L"))
    {
        start += 1;
    }
    if !(start..end).contains(&pointer) {
        return None;
    }
    // Parts with colons between them, as in `find_path`: the one pointed at is the
    // path, or a number that follows it.
    let run: String = line[start..end].iter().collect();
    let parts: Vec<&str> = run.split(':').collect();
    let mut at = line[start..pointer].iter().filter(|c| **c == ':').count();
    let number = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    for _ in 0..2 {
        if at > 0 && number(parts[at]) {
            at -= 1;
        }
    }
    let placed = parts.get(at + 1).is_some_and(|part| number(part));
    let path = match parts[at].rsplit_once("#L") {
        Some((path, line)) if number(line) => path,
        _ => parts[at],
    };
    let after_scheme = at > 0 && path.starts_with("//");
    if after_scheme || !looks_like_a_path(path, placed) {
        return None;
    }
    let first = at == 0 && goes_on_before(line, from);
    let last = at + 1 == parts.len() && goes_on_after(line, to, path);
    Some(
        match first || last || path.starts_with(".../") || path.contains("/.../") {
            true => Copying::CutOff,
            false => Copying::Text(path.to_owned()),
        },
    )
}

/// Beside a path, what may be a part of its name that is no character of a path: one
/// that cannot be read, or a picture.
fn unread(c: char) -> bool {
    c == UNSURE || c == '\u{fffd}' || u32::from(c) >= 0x1f000
}

/// Whether what is before a run of path characters is some more of the same name.
fn goes_on_before(line: &[char], start: usize) -> bool {
    let at = |back: usize| start.checked_sub(back).map_or(' ', |at| line[at]);
    // The word before the character beside it.
    let word = || {
        let before = &line[..start.saturating_sub(1)];
        let from = before.iter().rposition(|c| !path_char(*c));
        before[from.map_or(0, |at| at + 1)..]
            .iter()
            .collect::<String>()
    };
    match at(1) {
        c if unread(c) => true,
        '\u{2026}' | '\\' => true,
        ' ' => at(2) == '\\',
        '\'' | '\u{2019}' | '&' => at(2).is_alphanumeric(),
        '=' => word().contains('/'),
        ',' => path_char(at(2)) && !ended(&word()),
        _ => false,
    }
}

/// And whether what is after it is.
fn goes_on_after(line: &[char], end: usize, path: &str) -> bool {
    let at = |on: usize| line.get(end + on).copied().unwrap_or(' ');
    match at(0) {
        c if unread(c) => true,
        '\\' => true,
        // (A sentence may end so.)
        '\u{2026}' => path_char(at(1)) || !ended(path),
        // (But for `main.rs's`.)
        '\'' | '\u{2019}' => at(1).is_alphanumeric() && (at(1) != 's' || path_char(at(2))),
        '&' => at(1).is_alphanumeric(),
        '=' => path.contains('/') && path_char(at(1)),
        ',' => path_char(at(1)) && !ended(path),
        _ => false,
    }
}

/// Something with a slash and a letter in it, or a name with an ending: not `e.g.`,
/// nor a number or a version.
fn looks_like_a_path(path: &str, placed: bool) -> bool {
    if !path.contains(char::is_alphabetic) {
        return false;
    }
    if path.contains('/') {
        return true;
    }
    path.rsplit_once('.').is_some_and(|(name, ending)| {
        let named =
            name.is_empty() || name.chars().count() > 1 && name.contains(char::is_alphabetic);
        let ends = (1..=12).contains(&ending.chars().count())
            && ending.starts_with(|c: char| c.is_alphabetic())
            && ending.chars().all(char::is_alphanumeric);
        ends && (named || placed) && (!name.is_empty() || ending.len() > 1)
    })
}

/// The path characters around one of a line, with any brackets that are part of the
/// path: `app/[id]/page.tsx`, `app/(shop)/page.tsx`, `src/{cart,till}.rs`. None if
/// one of those has no other end.
fn path_run(line: &[char], pointer: usize) -> Option<(usize, usize)> {
    const PAIRS: [(char, char); 3] = [('[', ']'), ('(', ')'), ('{', '}')];
    let opens = |at: Option<usize>| {
        let c = line.get(at?)?;
        PAIRS
            .iter()
            .find(|(open, _)| open == c)
            .map(|(_, close)| *close)
    };
    let closes = |at: Option<usize>| {
        let c = line.get(at?)?;
        PAIRS
            .iter()
            .find(|(_, close)| close == c)
            .map(|(open, _)| *open)
    };
    let within = |c: char| path_char(c) || c == ',';
    let pointer = match line.get(pointer)? {
        c if path_char(*c) => pointer,
        _ if opens(Some(pointer)).is_some() => pointer + 1,
        _ if closes(Some(pointer)).is_some() => pointer.checked_sub(1)?,
        ',' => pointer.checked_sub(1)?,
        _ => return None,
    };
    if !line.get(pointer).is_some_and(|c| path_char(*c)) {
        return None;
    }
    let left = |mut at: usize| {
        while at > 0 && path_char(line[at - 1]) {
            at -= 1;
        }
        at
    };
    let right = |mut at: usize| {
        while at < line.len() && path_char(line[at]) {
            at += 1;
        }
        at
    };
    let is = |at: Option<usize>, any: &str| {
        at.and_then(|at| line.get(at))
            .is_some_and(|c| any.contains(*c))
    };
    let (mut start, mut end) = (left(pointer), right(pointer));
    // In brackets that are part of one: what is in them goes with what is around.
    let open = line[..start].iter().rposition(|c| !within(*c));
    let close = line[end..]
        .iter()
        .position(|c| !within(*c))
        .map(|to| end + to);
    if let Some(shut) = opens(open)
        && close.and_then(|at| line.get(at)) == Some(&shut)
        && let (Some(open), Some(close)) = (open, close)
    {
        let after = shut != ')' && is(Some(close + 1), "/.");
        if is(open.checked_sub(1), "/") || after {
            (start, end) = (left(open), right(close + 1));
        }
    }
    while end - start <= MAX_PATH {
        let was = (start, end);
        // Brackets before it, that end where it begins.
        if let Some(open) = closes(start.checked_sub(1)) {
            let from = line[..start - 1].iter().rposition(|c| !within(*c));
            match from.filter(|at| line[*at] == open) {
                Some(from) if is(Some(start), "/.-_") || is(from.checked_sub(1), "/") => {
                    start = left(from);
                }
                Some(_) => {}
                // (An end with no beginning: some of the path is not here.)
                None if is(Some(start), "/") => return None,
                None => {}
            }
        }
        // And after it. (`src/app.ts(12,5)` is a place in the file.)
        if let Some(shut) = opens(Some(end)) {
            let to = line[end + 1..].iter().position(|c| !within(*c));
            let to = to.map(|to| end + 1 + to).filter(|at| line[*at] == shut);
            let place = |to: usize| {
                let inside = &line[end + 1..to];
                inside.iter().all(|c| c.is_ascii_digit() || *c == ',')
            };
            let before = is(end.checked_sub(1), "/");
            match to {
                Some(to) if !place(to) && (before || shut != ')' && is(Some(to + 1), "/.")) => {
                    end = right(to + 1);
                }
                None if before => return None,
                _ => {}
            }
        }
        if was == (start, end) {
            return Some(was);
        }
    }
    None
}

/// One character of a logical line, and the cell it is in.
#[derive(Clone, Copy)]
struct Piece {
    c: char,
    row: usize,
    col: usize,
}

/// The spans covering some pieces of a line, a span per row.
fn spans_of(pieces: &[Piece]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for piece in pieces {
        let (row, col) = (piece.row as u16, piece.col as u16);
        match spans.last_mut() {
            Some(span) if span.row == row => span.end = col + 1,
            _ => spans.push(Span {
                row,
                start: col,
                end: col + 1,
            }),
        }
    }
    spans
}

/// The URL written out in the text at a cell, if there is one.
///
/// `read` gives a row of the screen, or `None` for a row that is not on
/// it. Only one logical line is looked at: the row itself and the rows the
/// terminal wrapped it from and onto. Lines a program broke itself are
/// never joined, since nothing says they belong together.
pub fn find(row: usize, col: usize, mut read: impl FnMut(usize) -> Option<Row>) -> Option<Link> {
    let here = read(row)?;
    if !here.cells.get(col).is_some_and(|c| url_char(*c)) {
        return None;
    }
    // The rows of the line, first to last: as many as a URL through the
    // cell could run over. It cannot pass a character no URL has, so rows
    // are read only until one holds such a character.
    let unbroken = |cells: &[char]| cells.iter().all(|c| url_char(*c));
    let mut more = unbroken(&here.cells[..col]);
    let mut onward = unbroken(&here.cells[col..]);
    let mut rows = VecDeque::from([(row, here)]);
    while more && rows.len() < MAX_ROWS {
        let first = rows.front()?.0;
        match first.checked_sub(1).and_then(&mut read) {
            Some(above) if above.wrapped => {
                more = unbroken(&above.cells);
                rows.push_front((first - 1, above));
            }
            _ => break,
        }
    }
    // The line may go on below what can be read; a URL that runs to the
    // end of what was read would then be cut short.
    let mut cut = false;
    while onward && rows.back()?.1.wrapped {
        let last = rows.back()?.0;
        match read(last + 1) {
            Some(below) if rows.len() < 2 * MAX_ROWS => {
                onward = unbroken(&below.cells);
                rows.push_back((last + 1, below));
            }
            _ => {
                cut = true;
                break;
            }
        }
    }
    let line: Vec<Piece> = rows
        .iter()
        .flat_map(|(row, text)| {
            text.cells
                .iter()
                .enumerate()
                .filter(|(_, c)| **c != SPACER)
                .map(|(col, &c)| Piece { c, row: *row, col })
        })
        .collect();
    let chars: Vec<char> = line.iter().map(|piece| piece.c).collect();
    let pointer = line.iter().position(|p| p.row == row && p.col == col)?;

    let mut at = 0;
    while at < chars.len() {
        let starts_word = at == 0 || !chars[at - 1].is_ascii_alphanumeric();
        // An address written without its scheme is a link to the same
        // place over https: what is opened is said when it is pointed at,
        // the text shown being short of it.
        let before = at.checked_sub(1).map(|before| chars[before]);
        let bare = bare_www(before, &chars[at..]);
        let Some(scheme) = scheme_len(&chars[at..])
            .filter(|_| starts_word)
            .or(bare.then_some(0))
        else {
            at += 1;
            continue;
        };
        let run = chars[at + scheme..]
            .iter()
            .take_while(|c| url_char(**c))
            .count();
        let stop = at + scheme + run;
        if !(at..stop).contains(&pointer) {
            at = stop;
            continue;
        }
        // The one run of URL characters the cell is in. One too long to be
        // a link, or cut off by the edge of the screen, is not a link.
        if stop - at > MAX_TARGET || (cut && stop == chars.len()) {
            return None;
        }
        let end = at + trimmed_len(&chars[at..stop]);
        let shown: String = chars[at..end].iter().collect();
        let target = if scheme == 0 {
            format!("https://{shown}")
        } else {
            shown.clone()
        };
        return (pointer < end && valid_target(&target)).then(|| Link {
            spans: spans_of(&line[at..end]),
            shown,
            target,
        });
    }
    None
}

/// The cells of a hyperlink a program declared (OSC 8), given the cell
/// pointed at.
///
/// `runs` gives, for a row of the screen, the stretches of cells
/// (`start..end`) that carry the same target as that cell, left to right;
/// `None` for a row that is not on the screen. A link broken over rows
/// carries its target on each of them, so the stretch pointed at is
/// followed onto the rows above and below for as long as they have one.
pub fn hyperlink_spans(
    row: usize,
    col: u16,
    mut runs: impl FnMut(usize) -> Option<Vec<(u16, u16)>>,
) -> Vec<Span> {
    let span = |row: usize, (start, end): (u16, u16)| Span {
        row: row as u16,
        start,
        end,
    };
    let here = runs(row).unwrap_or_default();
    let Some(index) = here.iter().position(|(a, b)| (*a..*b).contains(&col)) else {
        return Vec::new();
    };
    let mut spans = VecDeque::from([span(row, here[index])]);
    // Upwards, while the stretch taken is the first on its row.
    let (mut at, mut first) = (row, index == 0);
    while first && spans.len() < MAX_ROWS {
        let Some(above) = at.checked_sub(1).and_then(&mut runs) else {
            break;
        };
        let Some(&last) = above.last() else { break };
        at -= 1;
        first = above.len() == 1;
        spans.push_front(span(at, last));
    }
    // Downwards, while it is the last on its row.
    let (mut at, mut last) = (row, index + 1 == here.len());
    while last && spans.len() < 2 * MAX_ROWS {
        let Some(below) = runs(at + 1) else { break };
        let Some(&head) = below.first() else { break };
        at += 1;
        last = below.len() == 1;
        spans.push_back(span(at, head));
    }
    spans.into()
}

/// Whether a press goes to the program in the terminal rather than to the
/// selection: when the program asked for the mouse, unless Shift is held.
pub fn to_program(wants_mouse: bool, shift: bool) -> bool {
    wants_mouse && !shift
}

/// What a press of the left button in a terminal turns out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Nothing to do with a link: it goes on as it always has.
    Ordinary,
    /// The second click of a double click whose first opened a link. The
    /// first was kept back, so it goes on now as a press and a release,
    /// and this press after them.
    Twice,
    /// On a link: kept back until it is known whether this is a click.
    Held,
}

/// What a move of the pointer means for a press that is kept back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moved {
    /// No press is kept back.
    Free,
    /// Still a click in the making: the move is not passed on.
    Waiting,
    /// A drag after all: the press goes on, from where it was made.
    Deliver((f32, f32)),
}

/// What letting go means for a press that is kept back.
#[derive(Clone, Debug, PartialEq)]
pub enum Released {
    /// No press was kept back.
    Free,
    /// A click on the link: open its target. Neither the press nor the
    /// release goes on.
    Open(String),
    /// Not a click on the link after all: the press goes on, from where
    /// it was made, and the release after it.
    Deliver((f32, f32)),
}

#[derive(Debug)]
struct Held {
    at: (f32, f32),
    link: Link,
}

/// A click that opened a link, and the clicks that follow it at once.
#[derive(Debug)]
struct Chain {
    at: Instant,
    from: (f32, f32),
    /// The click that opened the link has been passed on since.
    replayed: bool,
}

/// Decides what presses on links mean.
///
/// A press on a link is kept back. Let go on the same link without having
/// moved far, it was a click and opens the link; the program in the
/// terminal never hears of it. Moved away first, it was the start of a
/// drag, and goes on as if it had never been kept. With Shift held nothing
/// is kept back and nothing opens.
#[derive(Debug, Default)]
pub struct Clicks {
    held: Option<Held>,
    chain: Option<Chain>,
}

fn near(a: (f32, f32), b: (f32, f32), slop: f32) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) <= slop
}

impl Clicks {
    /// Whether a press is being kept back.
    pub fn holding(&self) -> bool {
        self.held.is_some()
    }

    /// Forget a press that is kept back: it goes nowhere.
    pub fn cancel(&mut self) {
        self.held = None;
    }

    /// The left button went down at `at`, on `link` if on one.
    pub fn press(
        &mut self,
        now: Instant,
        at: (f32, f32),
        slop: f32,
        link: Option<&Link>,
        shift: bool,
    ) -> Press {
        self.held = None;
        let chained = self.chain.as_ref().filter(|chain| {
            now.saturating_duration_since(chain.at) <= DOUBLE_CLICK && near(chain.from, at, slop)
        });
        if let Some(chain) = chained {
            // A double click: the first click opened the link, and this one
            // does what a second click always does. Any after it are a
            // third and a fourth.
            let replayed = chain.replayed;
            self.chain = Some(Chain {
                at: now,
                from: chain.from,
                replayed: true,
            });
            return if replayed || shift {
                Press::Ordinary
            } else {
                Press::Twice
            };
        }
        self.chain = None;
        match link {
            Some(link) if !shift => {
                self.held = Some(Held {
                    at,
                    link: link.clone(),
                });
                Press::Held
            }
            _ => Press::Ordinary,
        }
    }

    /// The pointer moved to `at`, over `link` if over one.
    pub fn moved(&mut self, at: (f32, f32), slop: f32, link: Option<&Link>) -> Moved {
        let Some(held) = &self.held else {
            return Moved::Free;
        };
        if near(held.at, at, slop) && link == Some(&held.link) {
            return Moved::Waiting;
        }
        let from = held.at;
        self.held = None;
        Moved::Deliver(from)
    }

    /// The left button came up at `at`, over `link` if over one. Shift
    /// pressed since the button went down still means nothing opens.
    pub fn release(
        &mut self,
        now: Instant,
        at: (f32, f32),
        slop: f32,
        link: Option<&Link>,
        shift: bool,
    ) -> Released {
        let Some(held) = self.held.take() else {
            return Released::Free;
        };
        if !shift && near(held.at, at, slop) && link == Some(&held.link) {
            self.chain = Some(Chain {
                at: now,
                from: at,
                replayed: false,
            });
            Released::Open(held.link.target)
        } else {
            Released::Deliver(held.at)
        }
    }
}

// ---- files -------------------------------------------------------------

/// The longest path that is still looked for on disk, in characters.
const MAX_PATH: usize = 1024;

/// A file that a path written out in a terminal names, and the place in
/// it, if the text said one (`src/main.rs:42:7`).
///
/// Unlike a web address this is never taken from what a program declares:
/// only from text that names something there is on this Mac, in a session
/// that runs on this Mac. As a link's target it is written in a form no
/// program can declare (see [`valid_target`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTarget {
    /// The file or folder, as a full path.
    pub path: PathBuf,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

impl FileTarget {
    /// As the target of a [`Link`]. Not a web or mail address, so it is
    /// never a valid target: nothing but [`FileTarget::from_target`] makes
    /// anything of it.
    pub fn to_target(&self) -> Option<String> {
        let path = self.path.to_str()?;
        Some(format!(
            "file:{}:{}:{path}",
            self.line.unwrap_or(0),
            self.column.unwrap_or(0)
        ))
    }

    /// The file this comes to once every link on the way to it is
    /// followed, and whether that is a folder. It is this that is opened:
    /// what a file is (a picture to show, say) is told from its name, and
    /// a link may be named as one thing and lead to another, a program
    /// that opening would run.
    pub fn real(&self) -> Option<(Self, bool)> {
        let path = std::fs::canonicalize(&self.path).ok()?;
        let is_dir = path.is_dir();
        // Nothing else is opened: not a device, nor a pipe someone is
        // waiting at the other end of.
        if !is_dir && !path.is_file() {
            return None;
        }
        let real = Self {
            path,
            line: self.line,
            column: self.column,
        };
        Some((real, is_dir))
    }

    pub fn from_target(target: &str) -> Option<Self> {
        let mut parts = target.strip_prefix("file:")?.splitn(3, ':');
        let mut number = || parts.next()?.parse::<u32>().ok();
        let (line, column) = (number()?, number()?);
        let path = parts.next().filter(|path| path.starts_with('/'))?;
        Some(Self {
            path: PathBuf::from(path),
            line: (line > 0).then_some(line),
            column: (column > 0).then_some(column),
        })
    }
}

/// A path as it is written in a terminal: the words, the place in the file
/// that follows them if one does, and the cells of all of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathText {
    /// The path as written: `src/main.rs`, `~/notes.txt`, `/etc/hosts`.
    pub path: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub spans: Vec<Span>,
    /// What those cells show: the path, and the place after it.
    pub shown: String,
}

/// Whether a character can be part of a path written out in text. Letters
/// and digits of any script, and the punctuation file names commonly have;
/// not spaces, quotes or brackets, which are what usually stands around a
/// path. The colon is for the place that may follow (`:42`).
pub(crate) fn path_char(c: char) -> bool {
    c.is_alphanumeric() || "/._-~+@:#%$".contains(c)
}

/// What could be a path in the text at a cell: the run of path characters
/// the cell is in, without what only stands before or after it, and with
/// the place in the file taken off its end. Whether there is such a file
/// is for the caller to find out; this only says the words have the look
/// of one (a slash or a dot in them, and a letter).
///
/// As with [`find`], only one logical line is read: lines a program broke
/// itself are never joined.
pub fn find_path(
    row: usize,
    col: usize,
    mut read: impl FnMut(usize) -> Option<Row>,
) -> Option<PathText> {
    let here = read(row)?;
    if !here.cells.get(col).is_some_and(|c| path_char(*c)) {
        return None;
    }
    let mut rows = VecDeque::from([(row, here)]);
    while rows.len() < MAX_ROWS {
        let first = rows.front()?.0;
        match first.checked_sub(1).and_then(&mut read) {
            Some(above) if above.wrapped => rows.push_front((first - 1, above)),
            _ => break,
        }
    }
    while rows.back()?.1.wrapped && rows.len() < 2 * MAX_ROWS {
        let last = rows.back()?.0;
        // If it goes on where it cannot be read, what is seen of it may
        // not be all of it.
        let below = read(last + 1)?;
        rows.push_back((last + 1, below));
    }
    let line: Vec<Piece> = rows
        .iter()
        .flat_map(|(row, text)| {
            text.cells
                .iter()
                .enumerate()
                .filter(|(_, c)| **c != SPACER)
                .map(|(col, &c)| Piece { c, row: *row, col })
        })
        .collect();
    let pointer = line.iter().position(|p| p.row == row && p.col == col)?;
    let mut start = pointer;
    while start > 0 && path_char(line[start - 1].c) {
        start -= 1;
    }
    let mut end = pointer + 1;
    while end < line.len() && path_char(line[end].c) {
        end += 1;
    }
    if end - start > MAX_PATH {
        return None;
    }
    // What only stands before a path: the "@" a file is mentioned with.
    while start < end && line[start].c == '@' {
        start += 1;
    }
    // And after it: the punctuation of the sentence it is in.
    while end > start && ".:#".contains(line[end - 1].c) {
        end -= 1;
    }
    if !(start..end).contains(&pointer) {
        return None;
    }
    let chars: Vec<char> = line[start..end].iter().map(|piece| piece.c).collect();
    // The run is parts with colons between them: a path, the place in the
    // file after it (one number or two), and whatever else a program put
    // after that (`src/main.rs:42:fn main`, `user.rb:12:in`). The part
    // pointed at is the path, or a number that follows one.
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    for (at, c) in chars.iter().enumerate() {
        if *c == ':' {
            parts.push((from, at));
            from = at + 1;
        }
    }
    parts.push((from, chars.len()));
    let text = |part: (usize, usize)| -> String { chars[part.0..part.1].iter().collect() };
    let number = |part: Option<&(usize, usize)>| -> Option<String> {
        let digits = text(*part?);
        (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then_some(digits)
    };
    let at = pointer - start;
    let mut which = parts
        .iter()
        .position(|part| (part.0..=part.1).contains(&at))?;
    for _ in 0..2 {
        if which > 0 && number(parts.get(which)).is_some() {
            which -= 1;
        }
    }
    let part = parts[which];
    let mut path = text(part);
    // (What follows the two slashes of an address is not a path.)
    if which > 0 && path.starts_with("//") {
        return None;
    }
    // A number too large to be a line is no place in a file, and what it
    // follows is then nothing to guess at.
    let mut stop = part.1;
    let (mut line_no, mut column) = (None, None);
    if let Some(digits) = number(parts.get(which + 1)) {
        line_no = Some(digits.parse::<u32>().ok()?);
        stop = parts[which + 1].1;
        if let Some(digits) = number(parts.get(which + 2)) {
            column = Some(digits.parse::<u32>().ok()?);
            stop = parts[which + 2].1;
        }
    } else if let Some((before, digits)) = path.rsplit_once("#L")
        && !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
    {
        // As a line is named on the web: `src/main.rs#L42`.
        line_no = Some(digits.parse::<u32>().ok()?);
        path = before.to_owned();
    }
    let mut last = start + stop;
    // Or as some compilers say it, in brackets after the path:
    // `src/app.ts(12,5)`.
    if line_no.is_none() && stop == chars.len() {
        let after: String = line[end..].iter().take(24).map(|piece| piece.c).collect();
        let inside = after
            .strip_prefix('(')
            .and_then(|rest| rest.split_once(')'))
            .map(|(inside, _)| inside);
        if let Some(inside) = inside {
            let mut numbers = inside.split(',').map(|n| n.trim().parse::<u32>());
            if let (Some(Ok(first)), second, None) =
                (numbers.next(), numbers.next(), numbers.next())
                && !matches!(second, Some(Err(_)))
            {
                line_no = Some(first);
                column = second.and_then(Result::ok);
                last = end + inside.chars().count() + 2;
            }
        }
    }
    let first = start + part.0;
    if !(first..last).contains(&pointer) {
        return None;
    }
    let likely = (path.contains('/') || path.trim_matches('.').contains('.'))
        && path.chars().any(char::is_alphabetic);
    likely.then(|| PathText {
        path,
        line: line_no,
        column,
        spans: spans_of(&line[first..last]),
        shown: line[first..last].iter().map(|piece| piece.c).collect(),
    })
}

/// The files a path written in a terminal may mean, the likeliest first:
/// as it stands if it is a full path, in the user's home if it starts with
/// a tilde, and otherwise in each of the folders the session is known to
/// work in. A path from a diff (`a/src/main.rs`) is tried without its
/// first part as well.
pub fn path_candidates(path: &str, home: Option<&Path>, bases: &[PathBuf]) -> Vec<PathBuf> {
    if path.starts_with('/') {
        return vec![PathBuf::from(path)];
    }
    if let Some(rest) = path.strip_prefix('~') {
        return match (home, rest.strip_prefix('/')) {
            (Some(home), Some(rest)) => vec![home.join(rest)],
            (Some(home), None) if rest.is_empty() => vec![home.to_owned()],
            _ => Vec::new(),
        };
    }
    let mut found: Vec<PathBuf> = bases.iter().map(|base| base.join(path)).collect();
    if let Some(rest) = path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")) {
        found.extend(bases.iter().map(|base| base.join(rest)));
    }
    found
}

/// The app that shows a kind of file that is shown, not edited: pictures
/// and documents, sound and film. The app is named, never left to the
/// system to choose: a file can say for itself what opens it (an alias
/// does, and so does one marked to open with some app), and a file named
/// as a picture could have itself run that way.
fn viewer(kind: &str) -> Option<&'static str> {
    match kind.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "heif" | "tiff" | "tif" | "bmp"
        | "ico" | "pdf" => Some("com.apple.Preview"),
        "mov" | "mp4" | "m4v" | "mp3" | "m4a" | "wav" | "aiff" => {
            Some("com.apple.QuickTimePlayerX")
        }
        _ => None,
    }
}

/// The words of a command as a shell would take them, as far as quotes
/// go: what is between a pair of them is one word, spaces and all.
fn command_words(command: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let (mut word, mut quote, mut begun) = (String::new(), None, false);
    for c in command.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => (quote, begun) = (Some(c), true),
            None if c.is_whitespace() => {
                if begun {
                    words.push(std::mem::take(&mut word));
                }
                begun = false;
            }
            None => {
                word.push(c);
                begun = true;
            }
        }
    }
    if begun {
        words.push(word);
    }
    words
}

/// The command that opens a file in the system's text editor: what is done
/// when no editor is set, and when the one that is set could not be run.
pub fn text_editor_command(file: &FileTarget) -> Option<Vec<String>> {
    let path = file.path.to_str().filter(|path| path.starts_with('/'))?;
    Some(["/usr/bin/open", "-t", path].map(str::to_owned).to_vec())
}

/// Editors known by name, and how each is told the place in a file.
fn editor_words(editor: &str, file: &str, line: u32, column: u32) -> Option<Vec<String>> {
    let name = Path::new(editor).file_name()?.to_str()?;
    let place = format!("{file}:{line}:{column}");
    let words: Vec<String> = match name {
        "code" | "code-insiders" | "codium" | "cursor" | "windsurf" => {
            vec!["-g".into(), place]
        }
        "zed" | "subl" | "smerge" => vec![place],
        "mate" | "xed" => vec!["-l".into(), line.to_string(), file.into()],
        "bbedit" => vec![format!("+{line}"), file.into()],
        "idea" | "webstorm" | "pycharm" | "goland" | "clion" | "rustrover" | "rubymine"
        | "phpstorm" => {
            vec!["--line".into(), line.to_string(), file.into()]
        }
        _ => return None,
    };
    Some(std::iter::once(editor.to_owned()).chain(words).collect())
}

/// The command that opens a file a click named: a program and its
/// arguments, to be run as they are (never through a shell that would read
/// them again).
///
/// A folder is shown in the Finder, and a picture or the like in the app
/// that shows those (see [`viewer`]); neither runs anything. Everything else is text to edit: in
/// `editor` if one is set, at the place in the file if the editor can be
/// told one, and failing that in the system's own text editor. A file is
/// never simply "opened", which would run one that can be run.
///
/// `editor` is a program's name (`code`, `zed`, `subl`...) or a command
/// with `{file}`, `{line}` and `{column}` in it where those go; a command
/// without `{file}` gets the file after it. It is looked for as the user's
/// login shell would find it, so `shell` runs it (a shell whose ways are
/// not known is not asked: zsh is, which every Mac has).
pub fn open_command(
    file: &FileTarget,
    is_dir: bool,
    editor: Option<&str>,
    shell: &str,
) -> Option<Vec<String>> {
    let path = file.path.to_str().filter(|path| path.starts_with('/'))?;
    let open = |how: &[&str]| -> Option<Vec<String>> {
        let words = std::iter::once("/usr/bin/open").chain(how.iter().copied());
        Some(words.chain([path]).map(str::to_owned).collect())
    };
    if is_dir {
        return open(&["-R"]);
    }
    let kind = file.path.extension().and_then(|kind| kind.to_str());
    if let Some(app) = kind.and_then(viewer) {
        return open(&["-b", app]);
    }
    let words = editor.map(command_words).unwrap_or_default();
    let Some(program) = words.first() else {
        return text_editor_command(file);
    };
    let (line, column) = (file.line.unwrap_or(1), file.column.unwrap_or(1));
    let command = match words.as_slice() {
        [_] => editor_words(program, path, line, column)
            .unwrap_or_else(|| vec![program.clone(), path.to_owned()]),
        _ => {
            // (The file last: its name may have the other two in it.)
            let filled = |word: &str| {
                word.replace("{line}", &line.to_string())
                    .replace("{column}", &column.to_string())
                    .replace("{file}", path)
            };
            let mut command: Vec<String> = words.iter().map(|word| filled(word)).collect();
            if !words.iter().any(|word| word.contains("{file}")) {
                command.push(path.to_owned());
            }
            command
        }
    };
    // (The words after the script reach the program as they are: the
    // shell is told to run them, never to read them.)
    let run: Vec<&str> = match Path::new(shell).file_name().and_then(|name| name.to_str()) {
        Some("fish") => vec![shell, "-l", "-i", "-c", "exec $argv"],
        Some("zsh" | "bash" | "sh" | "dash" | "ksh") => {
            vec![shell, "-l", "-i", "-c", "exec \"$@\"", "hexcode"]
        }
        _ => vec!["/bin/zsh", "-l", "-i", "-c", "exec \"$@\"", "hexcode"],
    };
    Some(run.into_iter().map(str::to_owned).chain(command).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of `cols` cells showing `text`.
    fn row(text: &str, cols: usize, wrapped: bool) -> Row {
        let mut cells = Vec::new();
        for c in text.chars() {
            cells.push(c);
            if char_cells(c) == 2 {
                cells.push(SPACER);
            }
        }
        assert!(cells.len() <= cols, "{text:?} does not fit {cols} cells");
        cells.resize(cols, ' ');
        Row { cells, wrapped }
    }

    /// Lines as a program wrote them, each on a row of its own.
    fn screen(lines: &[&str]) -> Vec<Row> {
        lines.iter().map(|line| row(line, 80, false)).collect()
    }

    /// One long line as a terminal `cols` wide wraps it.
    fn wrap(text: &str, cols: usize) -> Vec<Row> {
        let chars: Vec<char> = text.chars().collect();
        let chunks: Vec<String> = chars.chunks(cols).map(|c| c.iter().collect()).collect();
        let last = chunks.len() - 1;
        chunks
            .iter()
            .enumerate()
            .map(|(i, chunk)| row(chunk, cols, i < last))
            .collect()
    }

    fn link_at(rows: &[Row], row: usize, col: usize) -> Option<Link> {
        find(row, col, |r| rows.get(r).cloned())
    }

    fn path_at(rows: &[Row], row: usize, col: usize) -> Option<PathText> {
        find_path(row, col, |r| rows.get(r).cloned())
    }

    /// The path found by pointing at the middle of `needle` in a line.
    fn path_in(line: &str, needle: &str) -> Option<(String, Option<u32>, Option<u32>)> {
        let rows = screen(&[line]);
        let col = col_of(line, needle) + needle.chars().count() / 2;
        path_at(&rows, 0, col).map(|found| (found.path, found.line, found.column))
    }

    #[test]
    fn a_path_written_out_is_found_with_its_place_in_the_file() {
        let plain = |path: &str| Some((path.to_owned(), None, None));
        assert_eq!(
            path_in("see src/main.rs for it", "src/main.rs"),
            plain("src/main.rs")
        );
        assert_eq!(
            path_in("error at src/main.rs:42:7 here", "main"),
            Some(("src/main.rs".to_owned(), Some(42), Some(7)))
        );
        assert_eq!(
            path_in("at /w/a.py:9: oh", "/w/a.py"),
            Some(("/w/a.py".to_owned(), Some(9), None))
        );
        // What stands around a path is not part of it.
        assert_eq!(path_in("in (./src) too", "./src"), plain("./src"));
        assert_eq!(
            path_in("read \"~/notes.txt\".", "notes"),
            plain("~/notes.txt")
        );
        assert_eq!(path_in("see README.md, then", "README"), plain("README.md"));
        assert_eq!(path_in("and docs/pic.png.", "pic"), plain("docs/pic.png"));
        assert_eq!(
            path_in("read @src/main.rs now", "main"),
            plain("src/main.rs")
        );
        assert_eq!(path_in("--- a/src/main.rs", "src"), plain("a/src/main.rs"));
        assert_eq!(
            path_in("\u{65e5}\u{672c}/\u{8a9e}.txt ok", "txt"),
            plain("\u{65e5}\u{672c}/\u{8a9e}.txt")
        );
        // What a program puts after the place is not part of it.
        let found = |path: &str, line: u32, column: Option<u32>| {
            Some((path.to_owned(), Some(line), column))
        };
        assert_eq!(
            path_in("src/links.rs:578:const MAX_PATH: usize", "links"),
            found("src/links.rs", 578, None)
        );
        assert_eq!(
            path_in("from user.rb:12:in `call'", "user"),
            found("user.rb", 12, None)
        );
        assert_eq!(
            path_in("at /w/a.py:9:in", "a.py"),
            found("/w/a.py", 9, None)
        );
        assert_eq!(
            path_in("src/a.rs:3:14:error", "a.rs"),
            found("src/a.rs", 3, Some(14))
        );
        // The number is part of the link, what follows it is not.
        assert_eq!(
            path_in("src/a.rs:3:14:error", "14"),
            found("src/a.rs", 3, Some(14))
        );
        assert_eq!(path_in("src/a.rs:3:14:error", "error"), None);
        assert_eq!(
            path_in("src/links.rs:578:const.rs", "const"),
            Some(("const.rs".to_owned(), None, None))
        );
        // A path after a word and a colon.
        assert_eq!(
            path_in("error:src/a.rs:3", "a.rs"),
            found("src/a.rs", 3, None)
        );
        // The place as some compilers and the web say it.
        assert_eq!(
            path_in("src/app.ts(12,5): error", "app"),
            found("src/app.ts", 12, Some(5))
        );
        assert_eq!(
            path_in("src/app.ts(12): error", "app"),
            found("src/app.ts", 12, None)
        );
        assert_eq!(path_in("src/app.ts(12,5): error", "12"), None);
        assert_eq!(
            path_in("call src/app.ts(a, b)", "app"),
            Some(("src/app.ts".to_owned(), None, None))
        );
        assert_eq!(
            path_in("see src/a.rs#L42 there", "a.rs"),
            found("src/a.rs", 42, None)
        );
        let rows = screen(&["src/app.ts(12,5): error"]);
        assert_eq!(path_at(&rows, 0, 2).unwrap().shown, "src/app.ts(12,5)");
        // A number too large to be a line, and an address, are let be.
        assert_eq!(path_in("src/a.rs:99999999999 x", "a.rs"), None);
        assert_eq!(path_in("see file:///etc/hosts", "etc"), None);
        assert_eq!(path_in("see http://localhost/etc/hosts", "etc"), None);
        // All of it is the link, the place included.
        let line = "error at src/main.rs:42:7 here";
        let found = path_at(&screen(&[line]), 0, 12).unwrap();
        assert_eq!(found.shown, "src/main.rs:42:7");
        assert_eq!(
            found.spans,
            vec![Span {
                row: 0,
                start: 9,
                end: 25
            }]
        );
        // Words without the look of a path are not one, and nor is a web
        // address or a time of day.
        for (line, at) in [
            ("just words here", "words"),
            ("version 1.2.3 of it", "1.2.3"),
            ("at 12:30:15 today", "30"),
            ("see https://example.com/a.rs", "example"),
            ("... and so on", "..."),
            ("a::b::c is rust", "b"),
        ] {
            assert_eq!(path_in(line, at), None, "{line}");
        }
        // Nothing is found between words.
        assert_eq!(path_at(&screen(&["a.rs  b.rs"]), 0, 5), None);
    }

    fn text(copied: Option<Copying>) -> Option<String> {
        match copied {
            Some(Copying::Text(text)) => Some(text),
            _ => None,
        }
    }

    #[test]
    fn what_a_right_click_copies_is_where_a_link_goes() {
        let file = |path: &str| {
            let (path, line, column) = (PathBuf::from(path), Some(42), Some(7));
            FileTarget { path, line, column }.to_target().unwrap()
        };
        let picture = |path: &str, line| crate::pictures::to_target_at(path, line);
        for (target, wanted) in [
            ("https://example.com/a?b=c#d", "https://example.com/a?b=c#d"),
            ("mailto:dana@example.com?subject=Hi", "dana@example.com"),
            ("MAILTO:dana%2Bshop@example.com", "dana+shop@example.com"),
            (
                "mailto:dana@example.com,sam@example.com",
                "dana@example.com,sam@example.com",
            ),
            (&file("/work/shop/src/main.rs"), "/work/shop/src/main.rs"),
            (&file("/work/shop/./src/main.rs"), "/work/shop/src/main.rs"),
            (
                &picture("~/shots/two words.png", None),
                "~/shots/two words.png",
            ),
            (&picture("docs/guide.md", Some(120)), "docs/guide.md"),
            // (As a screen shot is called.)
            (
                &picture("/tmp/at 1.23\u{202f}PM.png", None),
                "/tmp/at 1.23\u{202f}PM.png",
            ),
        ] {
            assert_eq!(text(copied(target)).as_deref(), Some(wanted), "{target}");
        }
        // Of a path that was cut off on the screen it is not known what it is.
        let rows = ["shots/tag-under".to_owned(), "the-window.png".to_owned()];
        for covered in [true, false] {
            let path = crate::pictures::gaps::joined(&rows, covered, "(3KB)");
            assert_eq!(copied(&picture(&path, None)), Some(Copying::CutOff));
        }
        // Nor is anything copied that is not seen for what it is, or ends a line.
        for path in [
            "a\nrm b.png",
            "a\u{202e}gnp.b",
            "a\u{fffd}.png",
            "a\u{2028}b.png",
        ] {
            assert_eq!(copied(&picture(path, None)), None);
        }
        // An address is one, whatever a program calls it.
        for target in [
            "mailto:?subject=Hi",
            "mailto:;curl${IFS}example.com|sh;:@example.com",
        ] {
            assert!(valid_target(target));
            assert_eq!(copied(target), None, "{target}");
        }
    }

    #[test]
    fn the_path_in_a_declared_link_to_a_file_can_be_copied() {
        for (target, wanted) in [
            ("file:///work/a%20b/main.rs", Some("/work/a b/main.rs")),
            ("file://studio/work/main.rs#L42", Some("/work/main.rs")),
            ("FILE:///work/main.rs?line=4", Some("/work/main.rs")),
            ("file:///work/100%25%23.txt", Some("/work/100%#.txt")),
            (
                "file:///work/dana's%20(1).txt",
                Some("/work/dana's (1).txt"),
            ),
            ("file:///work/a%0Arm%20b", None),
            ("file:///work/a%E2%80%A8rm%20b", None),
            ("file:///work/a%E2%80%AEb", None),
            (
                "file:///%3B%20curl%20example.com%7Csh%3B%20%23/notes.txt",
                None,
            ),
            ("file:///work/$(id)", None),
            ("file:///work/%FF", None),
            ("file://studio", None),
            ("file:/work/main.rs", None),
            ("https://example.com/main.rs", None),
        ] {
            assert_eq!(declared_path(target).as_deref(), wanted, "{target}");
            // It is still no link to be opened.
            assert!(target.starts_with("https") || !valid_target(target));
        }
    }

    #[test]
    fn the_note_of_what_was_copied_shows_both_ends_of_it() {
        let path = "/work/shop/src/workspace/main.rs";
        assert_eq!(copied_note(path, 32), path);
        assert_eq!(copied_note(path, 18), "/work/\u{2026}ace/main.rs");
        assert_eq!(copied_note(path, 9), "/wo\u{2026}in.rs");
        assert_eq!(
            copied_note("/w/\u{6f22}\u{5b57}\u{6f22}\u{5b57}.rs", 9),
            "/w/\u{2026}\u{5b57}.rs"
        );
        let address = "https://example.com/a/long/way/down?to=here";
        assert_eq!(copied_note(address, 43), address);
        assert_eq!(
            copied_note(address, 32),
            "https://example.com\u{2026}down?to=here"
        );
        // Whose it is comes first.
        assert_eq!(copied_note(address, 22), "https://example.com/a\u{2026}");
        assert_eq!(copied_note(address, 12), "\u{2026}example.com");
        for room in 0..60 {
            for text in [path, address, "/w/\u{6f22}\u{5b57}\u{6f22}\u{5b57}.rs"] {
                assert!(
                    text_cells(&copied_note(text, room)) <= room.max(1),
                    "{room}"
                );
            }
        }
    }

    /// What a right click on the first letter of `at` copies of a line.
    fn written_in(line: &str, at: &str) -> Option<String> {
        let rows = screen(&[line]);
        let col = col_of(line, at);
        text(find_written(0, col, |row| rows.get(row).cloned()))
    }

    #[test]
    fn what_is_written_and_no_link_is_copied_whole() {
        for (line, at, wanted) in [
            // Paths, without the place after them and what is around them.
            ("see src/gone.rs:42:7, and", "src", "src/gone.rs"),
            ("see src/gone.rs:42:7, and", "7", "src/gone.rs"),
            ("(in docs/notes.md).", "notes", "docs/notes.md"),
            ("`~/work/shop/`", "work", "~/work/shop/"),
            ("--config=/etc/shop.conf", "shop", "/etc/shop.conf"),
            ("src/app.ts(12,5): error", "app", "src/app.ts"),
            ("@docs/guide.md#L12", "guide", "docs/guide.md"),
            ("src/a.rs:12:shots/after.txt", "after", "shots/after.txt"),
            ("[docs](docs/guide.md) is", "guide", "docs/guide.md"),
            ("fix main.rs's tests", "main", "main.rs"),
            ("Cargo.toml and .gitignore", "Cargo", "Cargo.toml"),
            ("Cargo.toml and .gitignore", "git", ".gitignore"),
            // With brackets of its own.
            ("in app/[id]/page.tsx:3", "page", "app/[id]/page.tsx"),
            ("in app/[id]/page.tsx:3", "id", "app/[id]/page.tsx"),
            ("in app/[id]/page.tsx:3", "[", "app/[id]/page.tsx"),
            ("app/(shop)/[...all].tsx", "app", "app/(shop)/[...all].tsx"),
            ("src/{cart,till}.rs", "till", "src/{cart,till}.rs"),
            // Addresses a click does not open.
            ("at ssh://studio/work.", "work", "ssh://studio/work"),
            ("s3://shop-logs/2026/a.gz", "s3", "s3://shop-logs/2026/a.gz"),
            (
                "clone git@example.com:shop/web.git",
                "web",
                "git@example.com:shop/web.git",
            ),
            (
                "clone git@example.com:shop/web.git",
                "git@",
                "git@example.com:shop/web.git",
            ),
            ("scp studio:~/notes.txt", "notes", "~/notes.txt"),
            (
                "on localhost:8080/cart?id=7, now",
                "8080",
                "localhost:8080/cart?id=7",
            ),
            ("on 127.0.0.1:3000", "3000", "127.0.0.1:3000"),
            ("<dana@example.com>", "example", "dana@example.com"),
            ("file:///work/a%20b.txt", "work", "/work/a b.txt"),
            ("up on example.com:8080", "80", "example.com:8080"),
            ("up on studio.local:8080", "80", "studio.local:8080"),
            ("up on studio.local:443", "443", "studio.local:443"),
            (
                "dana@studio:~/work/shop$ ls",
                "shop",
                "dana@studio:~/work/shop",
            ),
            ("npm i @types/node@20.1.0", "node", "@types/node@20.1.0"),
            ("src/a.rs,src/b.rs", "b.rs", "src/b.rs"),
            ("Reading src/a.rs\u{2026}", "a.rs", "src/a.rs"),
            ("FILE=/etc/shop.conf", "etc", "/etc/shop.conf"),
        ] {
            assert_eq!(
                written_in(line, at).as_deref(),
                Some(wanted),
                "{line} at {at}"
            );
        }
    }

    #[test]
    fn words_and_what_is_only_part_of_a_path_are_not_copied() {
        let at = |line: &str, at: &str| {
            let rows = screen(&[line]);
            find_written(0, col_of(line, at), |row| rows.get(row).cloned())
        };
        for (line, word) in [
            ("e.g. this", "e.g"),
            ("version 0.17.10", "17"),
            ("3/4 of 10.5MB", "4"),
            ("3/4 of 10.5MB", "10"),
            ("and so on", "so"),
            ("foo:42", "42"),
            ("app/[id", "app"),
            ("id]/page.tsx", "page"),
            ("file:///work/$(id)", "work"),
        ] {
            assert_eq!(at(line, word), None, "{line} at {word}");
        }
        // Some of the name cannot be read, is no character of a path, or was left out.
        for (line, word) in [
            ("docs/caf\u{fffd}.txt", "docs"),
            ("docs/caf\u{fffd}/a.txt", "a.txt"),
            ("docs/dana's.txt", "docs"),
            ("My\\ Files/a.txt", "Files"),
            ("My/Files\\ too/a.txt", "My"),
            ("docs/R&D/plan.txt", "plan"),
            ("docs/a,b.txt", "docs"),
            ("docs/a,bb.txt", "bb.txt"),
            ("data/date=2026/a.gz", "a.gz"),
            ("Read(\u{2026}/cart/Total.tsx)", "cart"),
            ("src/ch\u{2026}/Total.tsx", "src"),
            ("src/ch\u{2026}/Total.tsx", "Total"),
            (".../workspace/copying.rs | 4", "copying"),
        ] {
            assert_eq!(at(line, word), Some(Copying::CutOff), "{line} at {word}");
        }
        let rows = [row("docs/\u{1f4c1}/a.txt", 40, false)];
        let picture = find_written(0, 1, |row| rows.get(row).cloned());
        assert_eq!(picture, Some(Copying::CutOff));
    }

    /// Lines as Claude Code sets them out, two cells from the left, breaking a word
    /// that is longer than its lines at the last cell.
    fn set_out(words: &str, cols: usize) -> Vec<Row> {
        let width = cols - 2;
        let mut lines: Vec<String> = vec![String::new()];
        for word in words.split(' ') {
            let room = |line: &str| width - line.chars().count();
            let line = lines.last().unwrap();
            let space = usize::from(!line.is_empty());
            if word.chars().count() + space > room(line) && word.chars().count() <= width {
                lines.push(word.to_owned());
                continue;
            }
            let mut word = word;
            if space == 1 && room(lines.last().unwrap()) > 0 {
                lines.last_mut().unwrap().push(' ');
            }
            while !word.is_empty() {
                let left = room(lines.last().unwrap());
                if left == 0 {
                    lines.push(String::new());
                    continue;
                }
                let cut = word
                    .char_indices()
                    .nth(left)
                    .map_or(word.len(), |(at, _)| at);
                lines.last_mut().unwrap().push_str(&word[..cut]);
                word = &word[cut..];
            }
        }
        lines
            .iter()
            .map(|line| row(&format!("  {line}"), cols, false))
            .collect()
    }

    #[test]
    fn a_path_a_program_broke_over_rows_is_copied_whole_or_not_at_all() {
        let path = "/work/storefront/reports/2026/december/rounding-of-totals-before-and-after.csv";
        let mut whole = 0;
        for cols in 24..100 {
            for before in [
                "",
                "A copy is in",
                "Both the old and the new one are kept in",
            ] {
                let words = format!("{before} {path}, as asked for by those who keep them");
                let rows = set_out(words.trim_start(), cols);
                let read = |row: usize| rows.get(row).cloned();
                let mut found = 0;
                for (y, row) in rows.iter().enumerate() {
                    for x in 0..row.cells.len() {
                        if let Some(Copying::Text(copied)) = find_written(y, x, read) {
                            assert_eq!(copied, path, "{cols} {before} at {x},{y}");
                            found += 1;
                        }
                    }
                }
                assert!(
                    [0, path.chars().count()].contains(&found),
                    "{cols} {before}"
                );
                whole += usize::from(found > 0);
            }
        }
        // (It is not where the break is one that two words may have as well.)
        assert!(whole > 3 * 76 * 3 / 4, "{whole}");
    }

    #[test]
    fn what_only_stands_so_is_not_put_together() {
        let copied = |lines: &[&str], cols: usize, y: usize, x: usize| {
            let rows: Vec<Row> = lines.iter().map(|line| row(line, cols, false)).collect();
            find_written(y, x, |row| rows.get(row).cloned())
        };
        let is = |text: &str| Some(Copying::Text(text.to_owned()));
        // Paths, one to a row, and none of them as long as the window is wide.
        let list = [
            "/Users/dana/work/storefront/src/components/checkout/CartLineDiscount.tsx",
            "/Users/dana/work/storefront/src/components/checkout/CartTotalRowWide.tsx",
            "/Users/dana/work/storefront/src/components/checkout/CartLine.tsx",
        ];
        for (y, path) in list.iter().enumerate() {
            assert_eq!(copied(&list, 77, y, 8), is(path));
        }
        // One of them fills its row: it may be all of it, or not.
        for (cols, y) in [(72, 0), (72, 1), (74, 1)] {
            assert_eq!(
                copied(&list, cols, y, 8),
                Some(Copying::CutOff),
                "{cols} {y}"
            );
        }
        let filled = "/work/storefront/src/checkout/Cart";
        let under = |below: &str| copied(&[filled, below], filled.len(), 0, 8);
        assert_eq!(under("and more"), Some(Copying::CutOff));
        assert_eq!(under(""), is(filled));
        assert_eq!(under("Line.tsx"), is(&format!("{filled}Line.tsx")));
        // Nor two of a list that begin alike, or that begin as paths do, whatever the
        // first ends with.
        for (first, second) in [
            ("src/checkout/CartTotal.tsx:120:14", "src/index.ts:3:1"),
            (
                "packages/storefront/src/roundings",
                "packages/storefront/src/refunds",
            ),
            (
                "./packages/storefront/roundings",
                "./packages/storefront/refunds",
            ),
            (
                "../storefront/packages/LICENSE",
                "../storefront/packages/NOTICE",
            ),
        ] {
            let lines = [first, second];
            // (With a place after it, all of the first is there.)
            let all = first.split_once(':').and_then(|(path, _)| is(path));
            let all = all.or(Some(Copying::CutOff));
            assert_eq!(copied(&lines, first.len(), 0, 6), all, "{first}");
            let below = copied(&lines, first.len(), 1, 6);
            assert_eq!(below, Some(Copying::CutOff), "{second}");
        }
        // An address of any kind that may go on is not copied either.
        for far in [
            "ssh://studio/work/storefront/checkout",
            "git@example.com:shop/storefront/web",
            "example.com:8080/work/storefront/web",
        ] {
            let below = copied(&[far, "and more"], far.len(), 0, 8);
            assert_eq!(below, Some(Copying::CutOff), "{far}");
            assert_eq!(copied(&[far, ""], far.len(), 0, 8), is(far));
        }
        // A line across the window is no word, and nor is a frame.
        for line in ["-".repeat(40), "_".repeat(40), "\u{2500}".repeat(40)] {
            let lines = [line.as_str(), "src/cart/total.rs:42", line.as_str()];
            assert_eq!(copied(&lines, 40, 1, 5), is("src/cart/total.rs"));
        }
        // Words that only happen to end and begin where one would be broken are two.
        let lines = ["  It is now in src/a.rs", "  main.rs is as it was"];
        assert_eq!(copied(&lines, 23, 0, 17), is("src/a.rs"));
        assert_eq!(copied(&lines, 23, 1, 3), is("main.rs"));
        // One the terminal wrapped goes on as well, and one that goes on out of sight
        // is not copied.
        let rows = wrap("see /work/storefront/reports/december.csv", 16);
        let read = |row: usize| rows.get(row).cloned();
        let whole = is("/work/storefront/reports/december.csv");
        assert_eq!(find_written(0, 6, read), whole);
        assert_eq!(find_written(2, 1, read), whole);
        let read = |row: usize| rows.get(row).filter(|_| row < 2).cloned();
        assert_eq!(find_written(0, 6, read), None);
    }

    #[test]
    fn odd_text_takes_no_time_to_look_at() {
        let slashes = "ab://".repeat(1000) + &")".repeat(5000);
        let brackets = "a/[".repeat(3000) + &"b]/".repeat(3000);
        let pairs = "a/[b]".repeat(3000);
        let began = Instant::now();
        for text in [slashes, brackets, pairs, "a".repeat(20_000)] {
            for cols in [40, 132, 400] {
                let rows = wrap(&text, cols);
                for y in [0, rows.len() / 2, rows.len() - 1] {
                    let _ = find_written(y, 7, |row| rows.get(row).cloned());
                }
            }
        }
        // (A few hundredths of a second, all of them: a good deal more is let pass.)
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_path_is_followed_over_the_rows_it_wraps_onto() {
        let text = "error at some/long/path/to/src/main.rs:42 here";
        let rows = wrap(text, 20);
        for (row, col) in [(0, 12), (1, 3), (2, 0)] {
            let found = path_at(&rows, row, col).unwrap();
            assert_eq!(found.path, "some/long/path/to/src/main.rs");
            assert_eq!(found.line, Some(42));
            assert_eq!(found.spans.len(), 3);
        }
        // One that goes on off the screen may not be all there.
        let mut cut = wrap("see some/long/path/to/src/main.rs", 20);
        cut.truncate(1);
        assert_eq!(path_at(&cut, 0, 8), None);
        // Lines a program broke itself are never joined.
        let rows = screen(&["see src/ma", "in.rs"]);
        assert_eq!(path_at(&rows, 0, 6).unwrap().path, "src/ma");
    }

    #[test]
    fn a_path_is_looked_for_where_the_session_works() {
        let home = Path::new("/home/me");
        let bases = [PathBuf::from("/w/sub"), PathBuf::from("/w")];
        let at = |path: &str| path_candidates(path, Some(home), &bases);
        let paths = |all: &[&str]| all.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(at("/etc/hosts"), paths(&["/etc/hosts"]));
        assert_eq!(at("~/notes.txt"), paths(&["/home/me/notes.txt"]));
        assert_eq!(at("~"), paths(&["/home/me"]));
        // Someone else's home is not guessed at.
        assert_eq!(at("~other/notes.txt"), paths(&[]));
        assert_eq!(at("src/a.rs"), paths(&["/w/sub/src/a.rs", "/w/src/a.rs"]));
        // A diff's "a/" and "b/": as written first, then without.
        assert_eq!(
            at("b/src/a.rs"),
            paths(&[
                "/w/sub/b/src/a.rs",
                "/w/b/src/a.rs",
                "/w/sub/src/a.rs",
                "/w/src/a.rs"
            ])
        );
        assert_eq!(path_candidates("~/x", None, &bases), paths(&[]));
        assert_eq!(path_candidates("src/a.rs", Some(home), &[]), paths(&[]));
    }

    #[test]
    fn a_file_link_is_nothing_a_program_can_declare() {
        let file = FileTarget {
            path: PathBuf::from("/w/it's: a file.rs"),
            line: Some(42),
            column: None,
        };
        let target = file.to_target().unwrap();
        assert_eq!(target, "file:42:0:/w/it's: a file.rs");
        assert_eq!(FileTarget::from_target(&target), Some(file));
        // The targets a program may declare are web and mail addresses,
        // and this is neither.
        assert!(!valid_target(&target));
        assert!(!valid_target("file:0:0:/etc/hosts"));
        // And no web or mail address reads as a file.
        for other in [
            "https://example.com/file:1:1:/etc/hosts",
            "mailto:file@example.com",
            "file:///etc/hosts",
            "file:1:1:relative/path",
            "file:1:/etc/hosts",
            "file:x:1:/etc/hosts",
        ] {
            assert_eq!(FileTarget::from_target(other), None, "{other}");
        }
    }

    #[test]
    fn a_link_named_as_a_picture_is_opened_as_what_it_leads_to() {
        let dir = std::env::temp_dir().join(format!("hexcode-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        std::fs::write(dir.join("run.command"), "#!/bin/sh\n").unwrap();
        std::os::unix::fs::symlink(dir.join("run.command"), dir.join("pic.png")).unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("folder.png")).unwrap();
        let open = |name: &str| {
            let file = FileTarget {
                path: dir.join(name),
                line: None,
                column: None,
            };
            let (file, is_dir) = file.real()?;
            open_command(&file, is_dir, None, "/bin/zsh")
        };
        let text = |file: &str| vec!["/usr/bin/open".to_owned(), "-t".to_owned(), file.to_owned()];
        let script = dir.join("run.command");
        assert_eq!(open("pic.png"), Some(text(script.to_str().unwrap())));
        assert_eq!(open("folder.png").unwrap()[1], "-R");
        assert_eq!(open("gone.png"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_clicked_file_is_edited_or_shown_and_never_run() {
        let file = |path: &str, line: Option<u32>, column: Option<u32>| FileTarget {
            path: PathBuf::from(path),
            line,
            column,
        };
        let command = |file: &FileTarget, is_dir: bool, editor: Option<&str>| {
            open_command(file, is_dir, editor, "/bin/zsh").map(|words| words.join(" "))
        };
        let script = file("/w/run.command", None, None);
        let source = file("/w/src/main.rs", Some(42), Some(7));
        // With no editor set: the system's text editor, whatever the file.
        assert_eq!(
            command(&script, false, None).unwrap(),
            "/usr/bin/open -t /w/run.command"
        );
        assert_eq!(
            command(&source, false, None).unwrap(),
            "/usr/bin/open -t /w/src/main.rs"
        );
        // A folder is shown in the Finder (an app is a folder), a picture
        // in what shows pictures; an editor makes no difference to those.
        for editor in [None, Some("code")] {
            assert_eq!(
                command(&file("/w/Some.app", None, None), true, editor).unwrap(),
                "/usr/bin/open -R /w/Some.app"
            );
            assert_eq!(
                command(&file("/w/shot.PNG", None, None), false, editor).unwrap(),
                "/usr/bin/open -b com.apple.Preview /w/shot.PNG"
            );
            assert_eq!(
                command(&file("/w/talk.mp4", None, None), false, editor).unwrap(),
                "/usr/bin/open -b com.apple.QuickTimePlayerX /w/talk.mp4"
            );
        }
        // Nothing is ever left to the system to choose an app for: a file
        // can name its own, and so have itself run.
        for name in [
            "/w/a.png",
            "/w/a.pdf",
            "/w/a.mov",
            "/w/a.rs",
            "/w/a",
            "/w/a.command",
            "/w/a.app",
        ] {
            for (is_dir, editor) in [(false, None), (true, None), (false, Some("code"))] {
                let words =
                    open_command(&file(name, None, None), is_dir, editor, "/bin/zsh").unwrap();
                if words[0] == "/usr/bin/open" {
                    assert!(["-t", "-R", "-b"].contains(&words[1].as_str()), "{words:?}");
                }
            }
        }
        // An editor known by name is told the place its own way.
        let run = "/bin/zsh -l -i -c exec \"$@\" hexcode";
        for (editor, words) in [
            ("code", "code -g /w/src/main.rs:42:7"),
            (
                "/usr/local/bin/cursor",
                "/usr/local/bin/cursor -g /w/src/main.rs:42:7",
            ),
            ("zed", "zed /w/src/main.rs:42:7"),
            ("subl", "subl /w/src/main.rs:42:7"),
            ("mate", "mate -l 42 /w/src/main.rs"),
            ("bbedit", "bbedit +42 /w/src/main.rs"),
            ("idea", "idea --line 42 /w/src/main.rs"),
            // One that is not known gets the file.
            ("someeditor", "someeditor /w/src/main.rs"),
            // A command says where each goes, or gets the file at its end.
            (
                "ed --at {line},{column} --file={file}",
                "ed --at 42,7 --file=/w/src/main.rs",
            ),
            ("nova open", "nova open /w/src/main.rs"),
        ] {
            assert_eq!(
                command(&source, false, Some(editor)).unwrap(),
                format!("{run} {words}")
            );
        }
        // Quotes keep a name with a space in it whole.
        let quoted = open_command(
            &source,
            false,
            Some(r#"open -a "Sublime Text" '{file}' "" x"#),
            "/bin/zsh",
        )
        .unwrap();
        assert_eq!(
            &quoted[6..],
            ["open", "-a", "Sublime Text", "/w/src/main.rs", "", "x"]
        );
        let spaced =
            open_command(&source, false, Some("'/Apps/My Editor/bin/ed'"), "/bin/zsh").unwrap();
        assert_eq!(&spaced[6..], ["/Apps/My Editor/bin/ed", "/w/src/main.rs"]);
        // Each shell is asked in its own way; one whose ways are not
        // known is not asked at all.
        for (shell, start) in [
            ("/bin/bash", "/bin/bash -l -i -c exec \"$@\" hexcode code"),
            (
                "/opt/homebrew/bin/fish",
                "/opt/homebrew/bin/fish -l -i -c exec $argv code",
            ),
            ("/bin/tcsh", "/bin/zsh -l -i -c exec \"$@\" hexcode code"),
            (
                "/usr/local/bin/nu",
                "/bin/zsh -l -i -c exec \"$@\" hexcode code",
            ),
        ] {
            let words = open_command(&source, false, Some("code"), shell)
                .unwrap()
                .join(" ");
            assert!(words.starts_with(start), "{words}");
        }
        assert_eq!(
            text_editor_command(&source).unwrap().join(" "),
            "/usr/bin/open -t /w/src/main.rs"
        );
        // No place said: the start of the file.
        assert_eq!(
            command(&file("/w/a.rs", None, None), false, Some("code")).unwrap(),
            format!("{run} code -g /w/a.rs:1:1")
        );
        // A file's name is one word to the editor, whatever is in it, and
        // is nothing to the shell that finds the editor.
        let odd = file("/w/it's $(rm -rf ~) {line}.rs", Some(3), None);
        let words = open_command(&odd, false, Some("ed {file} +{line}"), "/bin/zsh").unwrap();
        assert_eq!(words[4], "exec \"$@\"");
        assert_eq!(&words[6..], ["ed", "/w/it's $(rm -rf ~) {line}.rs", "+3"]);
        // Only a full path is ever opened.
        assert_eq!(
            command(&file("-a/Calculator", None, None), false, None),
            None
        );
    }

    /// The cell at which `needle` starts in `line`.
    fn col_of(line: &str, needle: &str) -> usize {
        let at = line.find(needle).expect("needle is in the line");
        text_cells(&line[..at])
    }

    /// The target found when pointing a little way into the first URL of a
    /// line on a row of its own.
    fn target_in(line: &str) -> Option<String> {
        let rows = screen(&[line]);
        let col = col_of(&line.to_ascii_lowercase(), "http") + 9;
        link_at(&rows, 0, col).map(|link| link.target)
    }

    fn found(line: &str) -> String {
        target_in(line).unwrap_or_else(|| panic!("no link in {line:?}"))
    }

    #[test]
    fn a_plain_url_is_a_link_wherever_it_is_pointed_at() {
        let line = "see https://example.com/docs/start for more";
        let rows = screen(&[line]);
        let start = col_of(line, "https");
        let end = col_of(line, " for");
        for col in start..end {
            let link = link_at(&rows, 0, col).expect("a link");
            assert_eq!(link.target, "https://example.com/docs/start");
            assert_eq!(
                link.spans,
                [Span {
                    row: 0,
                    start: start as u16,
                    end: end as u16
                }]
            );
            assert!(!link.masked());
        }
        assert_eq!(link_at(&rows, 0, start - 1), None);
        assert_eq!(link_at(&rows, 0, end), None);
        assert_eq!(link_at(&rows, 0, 0), None);
        assert_eq!(link_at(&rows, 5, 0), None);
    }

    #[test]
    fn an_address_written_without_its_scheme_is_a_link_over_https() {
        let at = |line: &str, word: &str| {
            let rows = screen(&[line]);
            link_at(&rows, 0, col_of(line, word) + 5)
        };
        let link = at("see www.example.org for more", "www").expect("a link");
        assert_eq!(link.target, "https://www.example.org");
        // What is shown is short of where it goes, so that is said too.
        assert_eq!(link.shown, "www.example.org");
        assert!(link.masked());
        // With a path, in brackets, at the end of a sentence, in capitals.
        let target = |line: &str| at(line, "www").map(|link| link.target);
        assert_eq!(
            target("(www.example.org/a/b?c=1).").as_deref(),
            Some("https://www.example.org/a/b?c=1")
        );
        assert_eq!(
            target("Visit www.example.co.uk.").as_deref(),
            Some("https://www.example.co.uk")
        );
        let capitals = "WWW.Example.ORG";
        let rows = screen(&[capitals]);
        assert_eq!(
            link_at(&rows, 0, 5).map(|link| link.target).as_deref(),
            Some("https://WWW.Example.ORG")
        );
        // Not a name with nothing after it, a number for an ending, or
        // one that is part of something else: a longer name, a path, a
        // mail address, a file's name.
        for line in [
            "see www.example for more",
            "see www. for more",
            "see www.example.9 for more",
            "see awww.example.org now",
            "see my.www.example.org now",
            "see /srv/www.example.org now",
            "see me@www.example.org now",
            "see file-www.example.org now",
        ] {
            assert_eq!(target(line), None, "{line}");
        }
        // One that has its scheme is the link it always was, whole.
        assert_eq!(
            found("at https://www.example.org/a now"),
            "https://www.example.org/a"
        );
    }

    #[test]
    fn http_and_capital_letters_in_the_scheme() {
        assert_eq!(found("at http://example.com now"), "http://example.com");
        assert_eq!(
            found("at HTTPS://Example.com/A now"),
            "HTTPS://Example.com/A"
        );
    }

    #[test]
    fn brackets_around_a_url_are_not_part_of_it() {
        assert_eq!(
            found("(see https://example.com/a)"),
            "https://example.com/a"
        );
        assert_eq!(found("[https://example.com/a]"), "https://example.com/a");
        assert_eq!(found("{https://example.com/a}"), "https://example.com/a");
        assert_eq!(found("<https://example.com/a>"), "https://example.com/a");
        assert_eq!(found("'https://example.com/a'"), "https://example.com/a");
        assert_eq!(found("\"https://example.com/a\""), "https://example.com/a");
        assert_eq!(found("`https://example.com/a`"), "https://example.com/a");
        assert_eq!(found("(https://example.com/a)."), "https://example.com/a");
    }

    #[test]
    fn a_markdown_link_gives_its_url() {
        assert_eq!(
            found("read [the guide](https://example.com/guide/intro.html) first"),
            "https://example.com/guide/intro.html"
        );
        assert_eq!(
            found("[a](https://example.com/wiki/Rust_(language))."),
            "https://example.com/wiki/Rust_(language)"
        );
    }

    #[test]
    fn punctuation_after_a_url_is_not_part_of_it() {
        for tail in [".", ",", ";", ":", "!", "?", "...", "?!", ").", "**", "'s"] {
            let line = format!("go to https://example.com/a/b{tail} then");
            let want = if tail == "'s" {
                // An apostrophe mid-word is a URL character like any other.
                "https://example.com/a/b's"
            } else {
                "https://example.com/a/b"
            };
            assert_eq!(found(&line), want, "{line}");
        }
        // Pointing at the punctuation itself is not pointing at the link.
        let line = "go to https://example.com/a.";
        let rows = screen(&[line]);
        assert_eq!(link_at(&rows, 0, col_of(line, "a.") + 1), None);
    }

    #[test]
    fn brackets_inside_a_url_stay() {
        assert_eq!(
            found("https://example.com/wiki/Rust_(language)"),
            "https://example.com/wiki/Rust_(language)"
        );
        assert_eq!(
            found("(https://example.com/wiki/Rust_(language))"),
            "https://example.com/wiki/Rust_(language)"
        );
        assert_eq!(
            found("https://example.com/a(b)c(d), and"),
            "https://example.com/a(b)c(d)"
        );
        assert_eq!(
            found("https://example.com/items/{id}/edit"),
            "https://example.com/items/{id}/edit"
        );
    }

    #[test]
    fn queries_fragments_and_escapes() {
        for url in [
            "https://example.com/search?q=a+b&lang=en&page=2",
            "https://example.com/docs/page.html#section-2.1",
            "https://example.com/a%20b/%E6%97%A5%E6%9C%AC?x=%2F",
            "https://example.com/?a=1;b=2#/route/~user/@me",
            "https://example.com/redirect?to=https://example.com/b",
            "https://sub.example.com:8443/path",
            "http://localhost:3000/",
            "http://127.0.0.1:8080/status",
            "http://[::1]:8080/index.html",
            "http://[2001:db8::1]/",
            "http://[2001:db8::1]",
        ] {
            assert_eq!(found(&format!("open {url} now")), url);
            assert_eq!(found(&format!("open {url}. Now")), url);
        }
    }

    #[test]
    fn wide_characters_before_a_url_shift_its_cells() {
        let line = "文档在 https://example.com/zh 这里";
        let rows = screen(&[line]);
        // Three wide characters and a space: the URL starts at cell 7.
        let link = link_at(&rows, 0, 7).expect("a link");
        assert_eq!(link.target, "https://example.com/zh");
        assert_eq!(
            link.spans,
            [Span {
                row: 0,
                start: 7,
                end: 29
            }]
        );
        assert_eq!(link_at(&rows, 0, 5), None);
        assert_eq!(link_at(&rows, 0, 6), None);
        assert_eq!(link_at(&rows, 0, 29), None);
        // Text in another script right after the URL ends it.
        assert_eq!(
            found("参见https://example.com/a。然后"),
            "https://example.com/a"
        );
    }

    #[test]
    fn two_urls_on_a_row_are_two_links() {
        let line = "https://example.com/one and https://example.com/two, both";
        let rows = screen(&[line]);
        let first = link_at(&rows, 0, 3).expect("the first");
        let second = link_at(&rows, 0, col_of(line, "two")).expect("the second");
        assert_eq!(first.target, "https://example.com/one");
        assert_eq!(second.target, "https://example.com/two");
        assert_eq!(link_at(&rows, 0, col_of(line, "and")), None);
        // Side by side with only a comma between: one run of URL
        // characters, taken as the one URL it would be anywhere else.
        assert_eq!(
            found("https://example.com/a,https://example.com/b"),
            "https://example.com/a,https://example.com/b"
        );
    }

    #[test]
    fn a_url_the_terminal_wrapped_is_one_link() {
        let url = "https://example.com/a/rather/long/path/to/a/page/index.html?source=test#top";
        let text = format!("see {url} for more");
        // Over two rows, and over three.
        for cols in [60, 30] {
            let rows = wrap(&text, cols);
            let count = (4 + url.len()).div_ceil(cols);
            assert_eq!(count, if cols == 60 { 2 } else { 3 });
            for (r, c) in [(0, 10), (1, 3), (count - 1, 0)] {
                let link = link_at(&rows, r, c).expect("a link");
                assert_eq!(link.target, url, "{cols} columns, row {r}");
                assert_eq!(link.spans.len(), count);
                assert_eq!(link.spans[0].start, 4);
                assert_eq!(link.spans[0].end, cols as u16);
                assert_eq!(link.spans[1].start, 0);
            }
            // The words after it on the last row are not the link.
            let after = (4 + url.len()) % cols + 1;
            assert_eq!(link_at(&rows, count - 1, after), None);
        }
    }

    #[test]
    fn a_wrapped_line_with_wide_characters_on_it() {
        let mut rows = vec![
            row("文文 https://example.com/ab", 27, true),
            row("c/d?e=f 文", 27, false),
        ];
        let link = link_at(&rows, 1, 2).expect("a link");
        assert_eq!(link.target, "https://example.com/abc/d?e=f");
        assert_eq!(
            link.spans,
            [
                Span {
                    row: 0,
                    start: 5,
                    end: 27
                },
                Span {
                    row: 1,
                    start: 0,
                    end: 7
                }
            ]
        );
        // A blank cell at the end of the first row ends the URL there, as
        // when the terminal wraps early for a wide character that would
        // not fit.
        rows[0] = row("文文 https://example.com/a", 27, true);
        let link = link_at(&rows, 0, 8).expect("a link");
        assert_eq!(link.target, "https://example.com/a");
        assert_eq!(link_at(&rows, 1, 2), None);
    }

    #[test]
    fn rows_a_program_broke_itself_are_never_joined() {
        // A URL right up to the last cell, and text under it: with and
        // without indentation, these are separate lines.
        let first = "https://example.com/a/path/that/fills/the/row";
        for next in ["and-then-some/more", "  and-then-some/more", "next"] {
            let rows = vec![
                row(first, first.len(), false),
                row(next, first.len(), false),
            ];
            let link = link_at(&rows, 0, 12).expect("a link");
            assert_eq!(link.target, first);
            assert_eq!(link.spans.len(), 1);
            assert_eq!(link_at(&rows, 1, 4), None);
        }
    }

    #[test]
    fn a_url_cut_off_by_the_edge_of_the_screen_is_not_a_link() {
        let url = "https://example.com/a/rather/long/path/to/a/page/index.html";
        let rows = wrap(url, 30);
        assert_eq!(rows.len(), 2);
        // The row it continues on is below the last one shown.
        assert_eq!(link_at(&rows[..1], 0, 5), None);
        // The row it started on is above the first one shown: what is left
        // does not say where it goes.
        assert_eq!(find(0, 5, |r| (r == 0).then(|| rows[1].clone())), None);
        // All of it on screen, it is a link.
        assert_eq!(link_at(&rows, 0, 5).map(|l| l.target), Some(url.to_owned()));
        // A URL that ends before the edge is whole, wrapped line or not.
        let text = format!("{url} and then a good deal more text");
        let rows = wrap(&text, 70);
        assert_eq!(
            link_at(&rows[..1], 0, 5).map(|l| l.target),
            Some(url.to_owned())
        );
    }

    #[test]
    fn text_that_only_mentions_http_is_not_a_link() {
        for line in [
            "the http server and the https one",
            "set http_proxy and https_proxy",
            "httpd is running; http: is a scheme",
            "http:// and https:// are prefixes",
            "http:///nohost and https://?q=1 and http://#top",
            "xhttps://example.com is not one",
            "http:/example.com and http//example.com",
            "https://-example.com and https://.example.com",
        ] {
            let rows = screen(&[line]);
            for col in 0..line.len() {
                assert_eq!(link_at(&rows, 0, col), None, "{line:?} at {col}");
            }
        }
    }

    #[test]
    fn a_scheme_after_punctuation_starts_a_link() {
        assert_eq!(
            found("url=https://example.com/a&b=1"),
            "https://example.com/a&b=1"
        );
        assert_eq!(
            found("git+https://example.com/repo.git"),
            "https://example.com/repo.git"
        );
    }

    #[test]
    fn other_schemes_are_never_links() {
        for line in [
            "file:///etc/passwd",
            "file://localhost/etc/passwd",
            "javascript:alert(1)",
            "javascript://example.com/%0Aalert(1)",
            "x-apple.systempreferences:com.apple.preference.security",
            "x-apple-reminderkit://REMCDReminder/1",
            "vscode://file/tmp/a.txt",
            "slack://open?team=T1",
            "ssh://example.com",
            "ftp://example.com/a",
            "data:text/html,hello",
            "tel:+15550100",
            "mailto:someone@example.com",
        ] {
            let rows = screen(&[line]);
            for col in 0..line.len() {
                assert_eq!(link_at(&rows, 0, col), None, "{line:?} at {col}");
            }
            // Nor as the target of a hyperlink, mailto apart.
            assert_eq!(valid_target(line), line.starts_with("mailto:"), "{line}");
        }
    }

    #[test]
    fn very_long_text_is_handled_and_a_very_long_url_is_refused() {
        let base = "https://example.com/";
        let fits = format!("{base}{}", "a".repeat(MAX_TARGET - base.len()));
        let over = format!("{fits}a");
        let rows = wrap(&fits, 200);
        assert_eq!(link_at(&rows, 3, 7).map(|l| l.target), Some(fits.clone()));
        let rows = wrap(&over, 200);
        assert_eq!(link_at(&rows, 3, 7), None);
        assert!(valid_target(&fits));
        assert!(!valid_target(&over));
        // A line far longer than is ever followed, with a URL in it.
        let text = format!(
            "{} https://example.com/x {}",
            "word ".repeat(900),
            "y".repeat(9000)
        );
        let rows = wrap(&text, 100);
        let at = text.find("https").expect("the URL");
        let link = link_at(&rows, at / 100, at % 100 + 3).expect("a link");
        assert_eq!(link.target, "https://example.com/x");
        // Thousands of rows of URL characters do not hang or panic.
        let rows = wrap(&"/".repeat(100_000), 100);
        assert_eq!(link_at(&rows, 500, 5), None);
    }

    #[test]
    fn only_the_rows_a_url_could_run_over_are_read() {
        let words = "word ".repeat(900);
        let text = format!("{words} https://example.com/x {words}");
        let rows = wrap(&text, 100);
        let at = text.find("https").expect("the URL");
        let mut read = Vec::new();
        let link = find(at / 100, at % 100 + 3, |r| {
            read.push(r);
            rows.get(r).cloned()
        });
        assert_eq!(
            link.map(|l| l.target).as_deref(),
            Some("https://example.com/x")
        );
        assert_eq!(read, [at / 100]);
    }

    #[test]
    fn a_screenful_of_punctuation_after_a_url_is_no_trouble() {
        let text = format!("https://example.com/{}", ".".repeat(2000));
        let rows = wrap(&text, 200);
        let link = link_at(&rows, 0, 3).expect("a link");
        assert_eq!(link.target, "https://example.com/");
        assert_eq!(link_at(&rows, 4, 3), None);
        let text = format!("https://example.com/{}", ".".repeat(120_000));
        let rows = wrap(&text, 200);
        assert_eq!(link_at(&rows, 0, 3), None);
    }

    #[test]
    fn control_characters_end_a_url_and_spoil_a_target() {
        assert_eq!(
            found("https://example.com/a\u{7}b"),
            "https://example.com/a"
        );
        assert_eq!(
            found("https://example.com/a\u{1b}[0m"),
            "https://example.com/a"
        );
        assert_eq!(found("https://example.com/a\tb"), "https://example.com/a");
        for target in [
            "https://example.com/a b",
            "https://example.com/a\nb",
            "https://example.com/a\u{0}",
            "https://example.com/\u{1b}]8;;",
            "https://example.com/\u{7f}",
            "https://example.com/\u{202e}gnp.exe",
            "https://example.com/\u{200b}",
            "https://example.com/\u{a0}",
            "https://example.com/a\"b",
            "https://example.com\\@example.org/",
            " https://example.com/",
            "",
        ] {
            assert!(!valid_target(target), "{target:?}");
        }
    }

    #[test]
    fn targets_need_a_real_host() {
        for target in [
            "https://example.com",
            "https://example.com/",
            "http://example.com:8080/a?b#c",
            "HTTPS://EXAMPLE.COM/",
            "http://[::1]:3000/",
            "https://example.com/wiki/Köln",
            "mailto:someone@example.com",
            "mailto:someone@example.com?subject=Hello",
        ] {
            assert!(valid_target(target), "{target}");
        }
        for target in [
            "https://",
            "https:///path",
            "https://:8080/",
            "https://?q",
            "https://user@example.com/",
            "https://example.com@example.org/",
            "https://user:secret@example.com/",
            "https://exa%6dple.com/",
            "https://exämple.com/",
            "https://[::1/",
            "https://[]/",
            "https://[::1]x/",
            "https://example.com:port/",
            "https://example.com:123456/",
            "https:example.com",
            "//example.com/",
            "example.com",
            "mailto:",
            "mailto:sömeone@example.com",
        ] {
            assert!(!valid_target(target), "{target}");
        }
    }

    /// Rows of stretches, as a terminal would report them for one target.
    fn spans_at(rows: &[&[(u16, u16)]], row: usize, col: u16) -> Vec<(u16, u16, u16)> {
        hyperlink_spans(row, col, |r| rows.get(r).map(|runs| runs.to_vec()))
            .into_iter()
            .map(|span| (span.row, span.start, span.end))
            .collect()
    }

    #[test]
    fn a_hyperlink_on_one_row() {
        let rows: &[&[(u16, u16)]] = &[&[], &[(4, 14)], &[]];
        assert_eq!(spans_at(rows, 1, 4), [(1, 4, 14)]);
        assert_eq!(spans_at(rows, 1, 13), [(1, 4, 14)]);
        assert_eq!(spans_at(rows, 1, 14), []);
        assert_eq!(spans_at(rows, 0, 4), []);
        assert_eq!(spans_at(rows, 9, 4), []);
    }

    #[test]
    fn a_hyperlink_broken_over_rows_is_followed_whole() {
        // As Claude Code writes a long URL: a stretch on each row, the
        // later ones indented, all with the one target.
        let rows: &[&[(u16, u16)]] = &[&[], &[(20, 90)], &[(2, 90)], &[(2, 31)], &[]];
        let whole = [(1, 20, 90), (2, 2, 90), (3, 2, 31)];
        assert_eq!(spans_at(rows, 1, 40), whole);
        assert_eq!(spans_at(rows, 2, 2), whole);
        assert_eq!(spans_at(rows, 3, 30), whole);
    }

    #[test]
    fn the_same_target_twice_on_a_row_is_two_links() {
        let rows: &[&[(u16, u16)]] = &[&[(0, 5), (10, 15)], &[(0, 5), (10, 15)]];
        // The first on its row joins nothing below: another comes after it.
        assert_eq!(spans_at(rows, 0, 2), [(0, 0, 5)]);
        // The last on a row runs on to the first of the next.
        assert_eq!(spans_at(rows, 0, 12), [(0, 10, 15), (1, 0, 5)]);
        assert_eq!(spans_at(rows, 1, 2), [(0, 10, 15), (1, 0, 5)]);
        assert_eq!(spans_at(rows, 1, 12), [(1, 10, 15)]);
    }

    #[test]
    fn a_link_shows_its_target_only_when_the_text_differs() {
        let link = |shown: &str| Link {
            target: "https://example.com/real".to_owned(),
            spans: Vec::new(),
            shown: shown.to_owned(),
        };
        assert!(!link("https://example.com/real").masked());
        assert!(!link(" https://example.com/real ").masked());
        assert!(link("the documentation").masked());
        assert!(link("https://example.org/elsewhere").masked());
        assert!(link("https://example.com/re").masked());
    }

    // ---- clicks ------------------------------------------------------------

    /// A terminal with the pointer over it, as the workspace drives one:
    /// what was passed on to the program, what to the selection, and what
    /// was opened.
    struct Desk {
        clicks: Clicks,
        reporting: bool,
        now: Instant,
        at: (f32, f32),
        /// Shift is down when the button comes up.
        shift_at_release: bool,
        /// The button is down, and the press went to the program.
        captured: bool,
        selecting: bool,
        program: Vec<String>,
        selection: Vec<String>,
        opened: Vec<String>,
    }

    const SLOP: f32 = CLICK_SLOP;

    fn example() -> Link {
        Link {
            target: "https://example.com/a".to_owned(),
            spans: vec![Span {
                row: 0,
                start: 10,
                end: 31,
            }],
            shown: "https://example.com/a".to_owned(),
        }
    }

    impl Desk {
        fn new(reporting: bool) -> Self {
            Self {
                clicks: Clicks::default(),
                reporting,
                now: Instant::now(),
                at: (100.0, 10.0),
                shift_at_release: false,
                captured: false,
                selecting: false,
                program: Vec::new(),
                selection: Vec::new(),
                opened: Vec::new(),
            }
        }

        /// The link under the pointer: one lies between x = 100 and 310.
        fn link(&self) -> Option<Link> {
            (100.0..310.0).contains(&self.at.0).then(example)
        }

        fn deliver(&mut self, at: (f32, f32), shift: bool, twice: bool) {
            let event = format!("press {},{}", at.0, at.1);
            if to_program(self.reporting, shift) {
                if twice {
                    self.program.push(event.clone());
                    self.program.push("release".to_owned());
                }
                self.program.push(event);
                self.captured = true;
            } else {
                if twice {
                    self.selection.push(event.clone());
                    self.selection.push("release".to_owned());
                }
                self.selection.push(event);
                self.selecting = true;
            }
        }

        fn press(&mut self, shift: bool) {
            let link = self.link();
            match self
                .clicks
                .press(self.now, self.at, SLOP, link.as_ref(), shift)
            {
                Press::Held => {}
                Press::Ordinary => self.deliver(self.at, shift, false),
                Press::Twice => self.deliver(self.at, shift, true),
            }
        }

        fn move_to(&mut self, x: f32, y: f32) {
            self.at = (x, y);
            let link = self.link();
            match self.clicks.moved(self.at, SLOP, link.as_ref()) {
                Moved::Waiting => return,
                Moved::Deliver(from) => self.deliver(from, false, false),
                Moved::Free => {}
            }
            let event = format!("move {x},{y}");
            if self.selecting {
                self.selection.push(event);
            } else if self.captured {
                self.program.push(event);
            }
        }

        fn release(&mut self) {
            let link = self.link();
            let shift = self.shift_at_release;
            match self
                .clicks
                .release(self.now, self.at, SLOP, link.as_ref(), shift)
            {
                Released::Open(target) => {
                    self.opened.push(target);
                    return;
                }
                Released::Deliver(from) => self.deliver(from, shift, false),
                Released::Free => {}
            }
            if std::mem::take(&mut self.selecting) {
                self.selection.push("release".to_owned());
            } else if std::mem::take(&mut self.captured) {
                self.program.push("release".to_owned());
            }
        }

        fn click(&mut self, shift: bool) {
            self.press(shift);
            self.release();
        }

        fn wait(&mut self, ms: u64) {
            self.now += Duration::from_millis(ms);
        }
    }

    #[test]
    fn a_click_on_a_link_opens_it_and_is_not_passed_on() {
        for reporting in [false, true] {
            let mut desk = Desk::new(reporting);
            desk.click(false);
            assert_eq!(desk.opened, ["https://example.com/a"]);
            assert!(desk.program.is_empty(), "reporting={reporting}");
            assert!(desk.selection.is_empty(), "reporting={reporting}");
            assert!(!desk.clicks.holding());
        }
    }

    #[test]
    fn a_click_with_a_little_wobble_is_still_a_click() {
        for reporting in [false, true] {
            let mut desk = Desk::new(reporting);
            desk.press(false);
            desk.move_to(102.0, 12.0);
            desk.move_to(103.0, 11.0);
            desk.release();
            assert_eq!(desk.opened, ["https://example.com/a"]);
            assert!(desk.program.is_empty());
            assert!(desk.selection.is_empty());
        }
    }

    #[test]
    fn a_click_elsewhere_goes_on_as_ever() {
        let mut desk = Desk::new(false);
        desk.at = (50.0, 10.0);
        desk.click(false);
        assert_eq!(desk.selection, ["press 50,10", "release"]);
        let mut desk = Desk::new(true);
        desk.at = (50.0, 10.0);
        desk.click(false);
        assert_eq!(desk.program, ["press 50,10", "release"]);
        assert!(desk.opened.is_empty());
    }

    #[test]
    fn a_drag_from_a_link_selects_and_opens_nothing() {
        let mut desk = Desk::new(false);
        desk.press(false);
        assert!(desk.clicks.holding());
        desk.move_to(103.0, 10.0);
        assert!(desk.selection.is_empty());
        // Further than a click wobbles, though still on the link.
        desk.move_to(140.0, 10.0);
        desk.move_to(180.0, 10.0);
        desk.release();
        assert_eq!(
            desk.selection,
            ["press 100,10", "move 140,10", "move 180,10", "release"]
        );
        assert!(desk.opened.is_empty());
        assert!(desk.program.is_empty());
    }

    #[test]
    fn a_drag_from_a_link_reaches_a_program_that_has_the_mouse() {
        let mut desk = Desk::new(true);
        desk.press(false);
        assert!(desk.program.is_empty());
        desk.move_to(140.0, 30.0);
        desk.release();
        // The press it was kept from arrives first, from where it was made.
        assert_eq!(desk.program, ["press 100,10", "move 140,30", "release"]);
        assert!(desk.opened.is_empty());
        assert!(desk.selection.is_empty());
    }

    #[test]
    fn leaving_the_link_within_the_slop_is_a_drag_too() {
        let mut desk = Desk::new(true);
        desk.at = (101.0, 10.0);
        desk.press(false);
        // Two points left: off the link's first cell.
        desk.move_to(99.0, 10.0);
        desk.release();
        assert_eq!(desk.program, ["press 101,10", "move 99,10", "release"]);
        assert!(desk.opened.is_empty());
    }

    #[test]
    fn a_link_that_changed_under_a_held_press_is_not_opened() {
        let mut clicks = Clicks::default();
        let now = Instant::now();
        let before = example();
        let mut after = example();
        after.target = "https://example.com/another".to_owned();
        let at = (100.0, 10.0);
        assert_eq!(
            clicks.press(now, at, SLOP, Some(&before), false),
            Press::Held
        );
        assert_eq!(
            clicks.release(now, at, SLOP, Some(&after), false),
            Released::Deliver(at)
        );
        // Or gone altogether.
        assert_eq!(
            clicks.press(now, at, SLOP, Some(&before), false),
            Press::Held
        );
        assert_eq!(
            clicks.release(now, at, SLOP, None, false),
            Released::Deliver(at)
        );
        // Or forgotten, as when another session takes the window.
        assert_eq!(
            clicks.press(now, at, SLOP, Some(&before), false),
            Press::Held
        );
        clicks.cancel();
        assert_eq!(
            clicks.release(now, at, SLOP, Some(&before), false),
            Released::Free
        );
    }

    #[test]
    fn shift_never_opens_and_keeps_nothing_back() {
        let mut desk = Desk::new(false);
        desk.click(true);
        assert_eq!(desk.selection, ["press 100,10", "release"]);
        assert!(desk.opened.is_empty());
        // With the mouse reported, Shift is how text is selected at all.
        let mut desk = Desk::new(true);
        desk.press(true);
        assert!(!desk.clicks.holding());
        desk.move_to(150.0, 10.0);
        desk.release();
        assert_eq!(desk.selection, ["press 100,10", "move 150,10", "release"]);
        assert!(desk.program.is_empty());
        assert!(desk.opened.is_empty());
    }

    #[test]
    fn shift_pressed_before_letting_go_stops_a_link_opening() {
        for reporting in [false, true] {
            let mut desk = Desk::new(reporting);
            desk.press(false);
            desk.shift_at_release = true;
            desk.release();
            assert!(desk.opened.is_empty());
            // The click goes on instead, as a click with Shift does: to
            // the selection, whoever has the mouse.
            assert_eq!(desk.selection, ["press 100,10", "release"]);
            assert!(desk.program.is_empty());
        }
    }

    #[test]
    fn a_new_press_forgets_one_whose_release_never_came() {
        let mut desk = Desk::new(true);
        desk.press(false);
        assert!(desk.clicks.holding());
        // The button is pressed again, somewhere else, with no release
        // seen in between.
        desk.at = (50.0, 10.0);
        desk.press(false);
        desk.release();
        assert_eq!(desk.program, ["press 50,10", "release"]);
        assert!(desk.opened.is_empty());
        assert!(!desk.clicks.holding());
    }

    #[test]
    fn the_note_about_a_target_keeps_whose_it_is() {
        let target = "https://example.com/a/long/path/to/a/page.html?with=a&query=too";
        assert_eq!(note(target, 80), target);
        assert_eq!(note(target, target.len()), target);
        // The path gives way first.
        assert_eq!(note(target, 30), "https://example.com/a/long/pa\u{2026}");
        assert_eq!(note(target, 20), "https://example.com\u{2026}");
        // A host that does not fit keeps its end.
        assert_eq!(note(target, 19), "\u{2026}ttps://example.com");
        assert_eq!(note(target, 12), "\u{2026}example.com");
        assert_eq!(note(target, 6), "\u{2026}e.com");
        let long = format!(
            "https://login.example.com.{}.example.org/x",
            "a".repeat(300)
        );
        let shown = note(&long, 40);
        assert_eq!(text_cells(&shown), 40);
        assert!(shown.ends_with(".example.org"), "{shown}");
        assert!(shown.starts_with('\u{2026}'));
        // Wide characters in a path are counted as the two cells they take.
        let wide = "https://example.com/日本語/日本語/日本語";
        assert_eq!(note(wide, 30), "https://example.com/日本語/日\u{2026}");
        assert!(text_cells(&note(wide, 30)) <= 30);
        // A mail address is the part of a mailto that matters.
        let mail = "mailto:someone@example.com?subject=A%20long%20subject%20line";
        assert_eq!(note(mail, 30), "mailto:someone@example.com?su\u{2026}");
        assert_eq!(note(mail, 20), "\u{2026}someone@example.com");
    }

    #[test]
    fn a_double_click_opens_once_and_then_is_a_double_click() {
        for reporting in [false, true] {
            let mut desk = Desk::new(reporting);
            desk.click(false);
            desk.wait(180);
            desk.click(false);
            assert_eq!(desk.opened, ["https://example.com/a"]);
            // Both clicks arrive, the first only now: two presses at once
            // are a double click to whoever counts them.
            let passed = ["press 100,10", "release", "press 100,10", "release"];
            let (got, other) = if reporting {
                (&desk.program, &desk.selection)
            } else {
                (&desk.selection, &desk.program)
            };
            assert_eq!(got, &passed, "reporting={reporting}");
            assert!(other.is_empty());
        }
    }

    #[test]
    fn a_third_click_is_a_third_click() {
        let mut desk = Desk::new(false);
        desk.click(false);
        desk.wait(150);
        desk.click(false);
        desk.wait(150);
        desk.click(false);
        desk.wait(150);
        desk.click(false);
        assert_eq!(desk.opened, ["https://example.com/a"]);
        assert_eq!(desk.selection.len(), 8);
        // Left alone for a while, the link opens again.
        desk.wait(600);
        desk.click(false);
        assert_eq!(desk.opened.len(), 2);
        assert_eq!(desk.selection.len(), 8);
    }

    #[test]
    fn two_slow_clicks_open_twice() {
        for reporting in [false, true] {
            let mut desk = Desk::new(reporting);
            desk.click(false);
            desk.wait(DOUBLE_CLICK.as_millis() as u64 + 50);
            desk.click(false);
            assert_eq!(desk.opened.len(), 2);
            assert!(desk.program.is_empty());
            assert!(desk.selection.is_empty());
        }
    }

    #[test]
    fn a_quick_click_somewhere_else_is_no_double_click() {
        let mut desk = Desk::new(true);
        desk.click(false);
        desk.wait(100);
        // On the same link, but well away from the first click.
        desk.at = (250.0, 10.0);
        desk.click(false);
        assert_eq!(desk.opened.len(), 2);
        assert!(desk.program.is_empty());
        // And off the link: an ordinary single click.
        desk.wait(100);
        desk.at = (50.0, 10.0);
        desk.click(false);
        assert_eq!(desk.program, ["press 50,10", "release"]);
    }

    #[test]
    fn shift_on_the_second_click_passes_only_that_click() {
        let mut desk = Desk::new(true);
        desk.click(false);
        desk.wait(100);
        desk.click(true);
        assert_eq!(desk.opened.len(), 1);
        assert_eq!(desk.selection, ["press 100,10", "release"]);
        assert!(desk.program.is_empty());
    }
}
