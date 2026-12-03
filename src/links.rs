//! Links in a terminal: which text is one, where it goes, and what a click
//! on it means.
//!
//! Everything here works on plain data, so it can be tested without a
//! terminal. What is on screen may have come from anywhere, another
//! machine included, and is treated as untrusted: only `http`, `https` and
//! `mailto` targets that pass [`valid_target`] are ever links.

use std::{
    collections::VecDeque,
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
        self.shown.trim() != self.target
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
        let Some(scheme) = scheme_len(&chars[at..]).filter(|_| starts_word) else {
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
        let target: String = chars[at..end].iter().collect();
        return (pointer < end && valid_target(&target)).then(|| Link {
            spans: spans_of(&line[at..end]),
            shown: target.clone(),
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
