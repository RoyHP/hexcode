//! A Markdown file, taken apart: what is one under another in it, what each
//! says and how that is written, in a form that is laid out for any width
//! without looking at the file again ([`super::lay`]).
//!
//! The file is read by pulldown-cmark, which gives what it finds one thing
//! after another; nothing here calls itself, however deep one thing is in
//! another. What it does not know is text to it, and is shown as such, and so
//! is HTML. The size of what is made is held to that of the file.

use std::{collections::HashMap, ops::Range};

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd,
};

use super::{Leads, leads};
use crate::{
    changes::ink::{self, Inker},
    links,
    session::cell_flags::{BOLD, ITALIC, STRIKE},
};

/// How a letter stands apart, besides being bold or the like. (The colours
/// are [`super::colours`]'s.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    #[default]
    Text,
    /// A heading, by its level: the first, the second, the third, any other.
    Head1,
    Head2,
    Head3,
    Head4,
    /// Code within a line.
    Code,
    /// A link that leads somewhere, and one that does not.
    Link,
    Idle,
    /// What is shown as it is written: HTML, and what a file says of itself
    /// at its top.
    Html,
    /// What stands before an item of a list; and a box that is ticked.
    Marker,
    Done,
    /// Lines, and other things that are there to look at and not to read.
    Faint,
    /// What code is made of (see `changes::ink`).
    Comment,
    Quoted,
    Number,
    Word,
    /// A quote that says what kind of note it is.
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

/// Some text that is written one way: up to where it goes (it begins where
/// the one before it ends), and where it begins in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub to: u32,
    pub at: u32,
    pub face: u8,
    pub ink: Ink,
    /// The link it is in, by its number; nothing, if it is in none.
    pub link: u32,
}

/// Text with its runs: where it begins in [`Doc::said`], and which of
/// [`Doc::runs`] are its. A line ends in it with a `\n`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rich {
    pub from: u32,
    pub runs: (u32, u32),
}

/// What a block is in: a quote, or an item of a list. The first of
/// [`Doc::frames`] is the page itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Around {
    Page,
    Quote(Ink),
    /// Which list, what stands before the item (in [`Doc::said`]), and
    /// whether it is ticked, if it has a box for that.
    Item {
        list: u32,
        marker: (u32, u32),
        done: Option<bool>,
    },
    /// A note at the foot of the page.
    Foot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub parent: u32,
    pub around: Around,
    /// The outermost list it is in.
    pub root: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub aligns: Vec<Alignment>,
    /// Every cell, and which of them are in each row. The first row is the
    /// heads of the columns.
    pub cells: Vec<Rich>,
    pub rows: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Lines that are broken where there is no more room: a paragraph, or a
    /// heading of this level.
    Text(Rich, u8),
    /// Lines that are as they are: code, and what is shown as it is written.
    Code(Rich),
    Written(Rich),
    Table(Box<Table>),
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: Kind,
    /// What it is in: one of [`Doc::frames`].
    pub frame: u32,
    /// How many of the items it is in begin with it.
    pub begins: u32,
    /// It is an item of a list whose items are one right under another.
    pub tight: bool,
    /// Where it begins in the file.
    pub at: u32,
}

/// A file taken apart.
#[derive(Debug, Default, PartialEq)]
pub struct Doc {
    /// The file as it is written.
    pub source: String,
    /// All that is said on the page, one thing after another.
    pub said: String,
    pub runs: Vec<Run>,
    pub blocks: Vec<Block>,
    pub frames: Vec<Frame>,
    /// Of each list, how many characters the widest of its markers has.
    pub lists: Vec<u16>,
    /// Where each link goes, as it is written; the first is none.
    links: Vec<String>,
    /// The headings by the names links have for them, and where each is in
    /// the file.
    heads: HashMap<String, u32>,
    /// It is not all UTF-8.
    pub lossy: bool,
    /// It is not to be laid out, being nested deeper than anything is that
    /// somebody wrote: only as it is written.
    pub plain: bool,
}

impl Doc {
    /// One that is only shown as it is written.
    pub(super) fn not_taken_apart() -> Self {
        Self {
            plain: true,
            ..Self::default()
        }
    }

    /// How much memory it takes, about.
    pub fn weight(&self) -> usize {
        let of = |many: usize, each: usize| many * each;
        self.source.len()
            + self.said.len()
            + of(self.runs.len(), size_of::<Run>())
            + of(self.blocks.len(), size_of::<Block>())
            + of(self.frames.len(), size_of::<Frame>())
            + self.links.iter().map(|link| link.len() + 24).sum::<usize>()
            + of(self.heads.len(), 64)
            + (self.blocks.iter())
                .map(|block| match &block.kind {
                    Kind::Table(table) => of(table.cells.len(), size_of::<Rich>()),
                    _ => 0,
                })
                .sum::<usize>()
    }

    /// Where a link goes, by its number.
    pub fn link(&self, number: u32) -> Option<&str> {
        let to = self.links.get(number as usize)?;
        (number > 0).then_some(to)
    }

    /// Where in the file the heading is that goes by a name.
    pub fn head(&self, name: &str) -> Option<u32> {
        self.heads.get(name).copied()
    }

    /// Whether there is nothing to be seen in it.
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.source.trim().is_empty()
    }
}

/// How many quotes and lists one line may begin, one in another. (To go
/// through a file takes as long as it has lines times how deep they are.)
const DEEP: usize = 250;
/// How many events are gone through between two looks at whether it is still
/// wanted.
const LOOK: usize = 1024;

/// The lines of a file, whichever way they end.
fn lines(source: &str) -> impl Iterator<Item = &str> {
    let whole = source.split('\n');
    whole.flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'))
}

/// Whether a line is in more quotes and lists than [`DEEP`], those it begins
/// itself among them. (What is in a list goes in by two cells at the least for
/// each it is in: a line far enough in may be in as many from lines before it.)
fn too_deep(source: &str) -> bool {
    lines(source)
        .filter(|line| 2 * line.len() > DEEP)
        .any(|line| {
            let bytes = line.as_bytes();
            // (After what stands before an item there is room, or nothing.)
            let apart = |at: usize| matches!(bytes.get(at), None | Some(b' ' | b'\t'));
            // (How far in it is counts where something begins there.)
            let (mut at, mut deep, mut far) = (0, 0, 0);
            while let Some(byte) = bytes.get(at) {
                let digits = bytes[at..].iter().take_while(|b| b.is_ascii_digit());
                let digits = digits.count();
                at += match byte {
                    b' ' | b'\t' => {
                        let room = bytes[at..].iter().take_while(|b| matches!(b, b' ' | b'\t'));
                        let (mut many, mut cells) = (0, 0);
                        for byte in room {
                            many += 1;
                            cells += if *byte == b'\t' { 4 } else { 1 };
                        }
                        far += cells / 2;
                        many
                    }
                    b'>' => {
                        deep += 1 + std::mem::take(&mut far);
                        1
                    }
                    b'-' | b'*' | b'+' if apart(at + 1) => {
                        deep += 1 + std::mem::take(&mut far);
                        1
                    }
                    _ if (1..=9).contains(&digits)
                        && matches!(bytes.get(at + digits), Some(b'.' | b')'))
                        && apart(at + digits + 1) =>
                    {
                        deep += 1 + std::mem::take(&mut far);
                        digits + 1
                    }
                    // (After the name of a note at the foot, `[^a]:`, more may begin.)
                    _ => match bytes[at..].windows(2).position(|two| two == b"]:") {
                        Some(to) => to + 2,
                        None => break,
                    },
                };
            }
            deep > DEEP
        })
}

/// Whether its tables would come to more cells than a file as large as may be
/// has room to write: a row with fewer than the first is filled up with empty
/// ones, however many that takes.
fn too_many_cells(source: &str) -> bool {
    const MOST: usize = 2_000_000;
    let (mut all, mut across) = (0usize, 0usize);
    for line in lines(source) {
        let line = line.trim_start_matches([' ', '\t', '>']);
        let dashes = line.contains('-') && line.contains('|');
        let dashes = dashes && line.bytes().all(|b| b"|-: \t".contains(&b));
        across = match line.is_empty() {
            true => 0,
            false if dashes => across.max(line.bytes().filter(|b| *b == b'|').count() + 1),
            false => across,
        };
        all = all.saturating_add(across);
    }
    all > MOST
}

/// What a file says of itself at its top, between two lines of dashes: where
/// that ends.
fn front(source: &str) -> Option<usize> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" {
        return None;
    }
    let mut at = first.len();
    for (n, line) in lines.enumerate() {
        at += line.len();
        match line.trim_end() {
            "" if n == 0 => return None,
            "---" | "..." => return Some(at),
            _ => {}
        }
    }
    None
}

/// Take a file apart: all but the file itself. None, if it is no longer wanted
/// before that is done.
pub(super) fn take_apart(source: &str, wanted: &dyn Fn() -> bool) -> Option<Doc> {
    let mut maker = Maker::new(source);
    maker.doc.plain = too_deep(source) || too_many_cells(source);
    if !maker.doc.plain {
        let front = front(source).unwrap_or(0);
        if front > 0 {
            maker.open(0);
            let said = source[..front].trim_end().replace("\r\n", "\n");
            maker.push(&said, 0, Ink::Html);
            maker.close(Kind::Written);
        }
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_GFM;
        let events = Parser::new_ext(&source[front..], options).into_offset_iter();
        for (n, (event, range)) in events.enumerate() {
            if n % LOOK == 0 && !wanted() {
                return None;
            }
            maker.take(event, front + range.start);
        }
        maker.end_text();
    }
    Some(maker.doc)
}

/// A list that is open: which, and the number of its next item.
struct List {
    id: u32,
    next: Option<u64>,
}

/// Code that is being read: what its language is called, what it says so
/// far, and where in the file each part of that begins.
struct Code {
    file: String,
    text: String,
    parts: Vec<(usize, usize)>,
}

struct Maker {
    doc: Doc,
    frame: u32,
    lists: Vec<List>,
    /// How many items have begun that nothing has been put in yet.
    begun: u32,
    /// What a note at the foot of the page is called, until it is said.
    foot: Option<String>,
    /// The text that is being put together, if one is: where it began.
    text: Option<Rich>,
    text_at: usize,
    /// It is a paragraph, and not the text of an item that has none.
    loose: bool,
    level: u8,
    bold: u32,
    italic: u32,
    strike: u32,
    /// The links it is in, and whether what comes is what a picture is
    /// called.
    links: Vec<u32>,
    picture: Option<Picture>,
    /// Something is to go on a line of its own after what there is.
    broken: bool,
    code: Option<Code>,
    html: bool,
    table: Option<Table>,
    known: HashMap<String, u32>,
    /// How many headings so far say the same.
    again: HashMap<String, u32>,
}

struct Picture {
    to: String,
    deep: u32,
    named: bool,
}

impl Maker {
    fn new(source: &str) -> Self {
        let page = Frame {
            parent: 0,
            around: Around::Page,
            root: 0,
        };
        Self {
            doc: Doc {
                said: String::with_capacity(source.len() + 64),
                frames: vec![page],
                // (Neither a list nor a link has the number nothing.)
                lists: vec![0],
                links: vec![String::new()],
                ..Doc::default()
            },
            frame: 0,
            lists: Vec::new(),
            begun: 0,
            foot: None,
            text: None,
            text_at: 0,
            loose: false,
            level: 0,
            bold: 0,
            italic: 0,
            strike: 0,
            links: Vec::new(),
            picture: None,
            broken: false,
            code: None,
            html: false,
            table: None,
            known: HashMap::new(),
            again: HashMap::new(),
        }
    }

    // ---- text ----------------------------------------------------------------

    fn open(&mut self, at: usize) {
        self.text = Some(Rich {
            from: self.doc.said.len() as u32,
            runs: (self.doc.runs.len() as u32, 0),
        });
        (self.text_at, self.broken) = (at, false);
    }

    /// Put some text after what there is.
    fn push(&mut self, text: &str, at: usize, ink: Ink) {
        // (The room that was before what is on a line of its own now, or after
        // that, is no part of the next.)
        let bare = match self.broken {
            true => text.trim_start_matches(' '),
            false => text,
        };
        let at = at + (text.len() - bare.len());
        let text = bare;
        if text.is_empty() {
            return;
        }
        let Some(open) = self.text else { return };
        if std::mem::take(&mut self.broken) && self.has_line() && text != "\n" {
            self.push("\n", at, Ink::Text);
        }
        let face = if self.bold > 0 { BOLD } else { 0 }
            | if self.italic > 0 { ITALIC } else { 0 }
            | if self.strike > 0 { STRIKE } else { 0 };
        let link = self.links.last().copied().unwrap_or(0);
        let from = self.doc.said.len() as u32;
        self.doc.said.push_str(text);
        let to = self.doc.said.len() as u32;
        let begun = self.doc.runs.len() as u32 > open.runs.0;
        let before = match self.doc.runs.len() {
            0 | 1 => 0,
            n => self.doc.runs[n - 2].to,
        };
        if let Some(last) = self.doc.runs.last_mut().filter(|_| begun) {
            let same = (last.face, last.ink, last.link) == (face, ink, link);
            // (Where it goes on in the file as well.)
            let start = before.max(open.from);
            if same && last.at as usize + (from - start) as usize == at {
                last.to = to;
                return;
            }
        }
        self.doc.runs.push(Run {
            to,
            at: at as u32,
            face,
            ink,
            link,
        });
    }

    /// Whether there is anything on the line that is being written.
    fn has_line(&self) -> bool {
        let from = self.text.map_or(0, |open| open.from as usize);
        let said = &self.doc.said[from..];
        !said.is_empty() && !said.ends_with('\n')
    }

    /// What was put together, with the web addresses in it made links.
    fn shut(&mut self) -> Option<Rich> {
        let mut rich = self.text.take()?;
        self.doc_addresses(rich);
        rich.runs.1 = self.doc.runs.len() as u32;
        Some(rich)
    }

    fn block(&mut self, kind: Kind, at: usize, tight: bool) {
        self.doc.blocks.push(Block {
            kind,
            frame: self.frame,
            begins: std::mem::take(&mut self.begun),
            tight,
            at: at as u32,
        });
    }

    fn close(&mut self, kind: impl FnOnce(Rich) -> Kind) {
        let at = self.text_at;
        if let Some(rich) = self.shut() {
            self.block(kind(rich), at, false);
        }
    }

    /// The text that is being put together is all of it, if there is one.
    fn end_text(&mut self) {
        let (at, level, tight) = (self.text_at, self.level, !self.loose);
        (self.level, self.loose) = (0, false);
        if self.table.is_some() {
            return;
        }
        if let Some(rich) = self.shut() {
            if level > 0 {
                self.name_head(rich, at);
            }
            self.block(Kind::Text(rich, level), at, tight && self.frame > 0);
        }
    }

    /// A heading goes by what it says, in small letters, with a dash for
    /// each space and nothing for what is no letter: as on GitHub, whose
    /// links to one are the ones people write.
    fn name_head(&mut self, rich: Rich, at: usize) {
        let said = &self.doc.said[rich.from as usize..];
        let mut name: String = said
            .chars()
            .take(links::MAX_TARGET)
            .flat_map(char::to_lowercase)
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect();
        let again = self.again.entry(name.clone()).or_insert(0);
        if *again > 0 {
            name = format!("{name}-{again}");
        }
        *again += 1;
        self.doc.heads.entry(name).or_insert(at as u32);
    }

    /// Have text there is no paragraph for be put together: that of an item
    /// whose list has none.
    fn text(&mut self, at: usize) {
        if self.text.is_none() {
            self.open(at);
            self.say_foot(at);
        }
    }

    /// What a note at the foot is called stands before what it says.
    fn say_foot(&mut self, at: usize) {
        if let Some(name) = self.foot.take() {
            self.push(&format!("[{name}] "), at, Ink::Marker);
        }
    }

    /// The number of a link that goes there.
    fn link_to(&mut self, to: &str) -> u32 {
        // (One that is longer goes nowhere, and is not kept for each of the
        // places that name it.)
        if to.len() > links::MAX_TARGET {
            return 0;
        }
        if let Some(known) = self.known.get(to) {
            return *known;
        }
        let number = self.doc.links.len() as u32;
        self.doc.links.push(to.to_owned());
        self.known.insert(to.to_owned(), number);
        number
    }

    /// The colour of what is in the link that is open, or in none.
    fn link_ink(&self, plain: Ink) -> Ink {
        let to = self.links.last().and_then(|link| self.doc.link(*link));
        match to {
            None => plain,
            Some(to) if leads(to) == Leads::Nowhere => Ink::Idle,
            Some(_) => Ink::Link,
        }
    }

    /// Make links of the web addresses that are written out in what was just
    /// put together, as a session does.
    fn doc_addresses(&mut self, rich: Rich) {
        let first = rich.runs.0 as usize;
        let said = &self.doc.said[rich.from as usize..];
        if !said.contains("://") && !said.contains("www.") {
            return;
        }
        let mut found: Vec<(Range<u32>, String)> = Vec::new();
        let mut at = 0;
        for word in said.split_inclusive([' ', '\n']) {
            let from = rich.from as usize + at;
            at += word.len();
            let short = word.len() <= 2 * links::MAX_TARGET;
            if short && (word.contains("://") || word.contains("www.")) {
                addresses(word, |range, to| {
                    let place = |n: usize| (from + n) as u32;
                    found.push((place(range.start)..place(range.end), to));
                });
            }
        }
        if found.is_empty() {
            return;
        }
        let runs = self.doc.runs.split_off(first);
        let mut from = rich.from;
        let mut found = found.into_iter().peekable();
        for run in runs {
            let plain = run.link == 0 && !matches!(run.ink, Ink::Code | Ink::Html);
            let part = |a: u32, b: u32| Run {
                to: b,
                at: run.at + (a - from),
                ..run
            };
            let mut at = from;
            while let Some((range, to)) = found.next_if(|(range, _)| range.start < run.to) {
                // (One that something else cuts into is left as it is.)
                if !plain || range.start < at || range.end > run.to {
                    continue;
                }
                if range.start > at {
                    self.doc.runs.push(part(at, range.start));
                }
                let link = self.link_to(&to);
                self.doc.runs.push(Run {
                    link,
                    ink: Ink::Link,
                    ..part(range.start, range.end)
                });
                at = range.end;
            }
            if at < run.to {
                self.doc.runs.push(part(at, run.to));
            }
            from = run.to;
        }
    }

    // ---- what comes ------------------------------------------------------------

    fn enter(&mut self, around: Around) {
        let root = match (around, self.doc.frames[self.frame as usize].root) {
            (Around::Item { list, .. }, 0) => list,
            (_, root) => root,
        };
        self.doc.frames.push(Frame {
            parent: self.frame,
            around,
            root,
        });
        self.frame = self.doc.frames.len() as u32 - 1;
    }

    fn leave(&mut self) {
        self.frame = self.doc.frames[self.frame as usize].parent;
    }

    fn take(&mut self, event: Event, at: usize) {
        if let Some(picture) = &mut self.picture {
            match event {
                Event::Start(_) => picture.deep += 1,
                Event::End(_) if picture.deep > 0 => picture.deep -= 1,
                Event::End(_) => self.end_picture(at),
                Event::Text(text) | Event::Code(text) => {
                    picture.named = true;
                    self.push(&text, at, self.link_ink(Ink::Text));
                }
                Event::SoftBreak | Event::HardBreak => self.push(" ", at, Ink::Text),
                _ => {}
            }
            return;
        }
        match event {
            Event::Start(tag) => self.start(tag, at),
            Event::End(tag) => self.end(tag, at),
            Event::Text(text) => {
                if let Some(code) = &mut self.code {
                    code.parts.push((code.text.len(), at));
                    code.text.push_str(&text);
                    return;
                }
                self.text(at);
                let plain = if self.html {
                    Ink::Html
                } else {
                    self.head_ink()
                };
                self.push(&text, at, self.link_ink(plain));
            }
            Event::Code(text) => {
                self.text(at);
                // (It begins after the sign it is between, one at the least.)
                self.push(&text, at + 1, Ink::Code);
            }
            // (Neither is ever made: what they are of is not asked for.)
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.text(at);
                self.push(&text, at, Ink::Text);
            }
            Event::Html(text) | Event::InlineHtml(text) => {
                self.text(at);
                self.push(&text.replace("\r\n", "\n"), at, Ink::Html);
            }
            Event::FootnoteReference(name) => {
                self.text(at);
                self.push(&format!("[{name}]"), at, Ink::Marker);
            }
            Event::SoftBreak => self.push(" ", at, self.head_ink()),
            Event::HardBreak => self.push("\n", at, Ink::Text),
            Event::Rule => {
                self.end_text();
                self.block(Kind::Rule, at, false);
            }
            Event::TaskListMarker(ticked) => {
                let frame = &mut self.doc.frames[self.frame as usize];
                if let Around::Item { done, .. } = &mut frame.around {
                    *done = Some(ticked);
                }
            }
        }
    }

    fn head_ink(&self) -> Ink {
        match self.level {
            0 => Ink::Text,
            1 => Ink::Head1,
            2 => Ink::Head2,
            3 => Ink::Head3,
            _ => Ink::Head4,
        }
    }

    fn start(&mut self, tag: Tag, at: usize) {
        match tag {
            Tag::Emphasis => {
                self.text(at);
                self.italic += 1;
            }
            Tag::Strong => {
                self.text(at);
                self.bold += 1;
            }
            Tag::Strikethrough => {
                self.text(at);
                self.strike += 1;
            }
            Tag::Link { dest_url, .. } => {
                self.text(at);
                let link = self.link_to(&dest_url);
                self.links.push(link);
            }
            Tag::Image { dest_url, .. } => {
                self.text(at);
                self.start_picture(&dest_url, at);
            }
            Tag::Superscript | Tag::Subscript => {}
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    let first = table.cells.len() as u32;
                    table.rows.push((first, first));
                }
            }
            Tag::TableCell => self.open(at),
            tag => {
                self.end_text();
                self.start_block(tag, at);
            }
        }
    }

    fn start_block(&mut self, tag: Tag, at: usize) {
        // (A note that begins with something else than text.)
        if self.foot.is_some() && !matches!(tag, Tag::Paragraph) {
            self.text(at);
            self.end_text();
        }
        match tag {
            Tag::Paragraph => {
                self.text(at);
                self.loose = true;
            }
            Tag::Heading { level, .. } => {
                self.text(at);
                (self.loose, self.level) = (true, level as u8);
            }
            Tag::CodeBlock(kind) => {
                let lang = match &kind {
                    CodeBlockKind::Fenced(info) => info.as_ref(),
                    CodeBlockKind::Indented => "",
                };
                self.code = Some(Code {
                    file: file_for(lang),
                    text: String::new(),
                    parts: Vec::new(),
                });
                self.text_at = at;
            }
            Tag::HtmlBlock => {
                self.html = true;
                self.open(at);
            }
            Tag::BlockQuote(kind) => {
                let (ink, name) = match kind {
                    None => (Ink::Faint, ""),
                    Some(BlockQuoteKind::Note) => (Ink::Note, "Note"),
                    Some(BlockQuoteKind::Tip) => (Ink::Tip, "Tip"),
                    Some(BlockQuoteKind::Important) => (Ink::Important, "Important"),
                    Some(BlockQuoteKind::Warning) => (Ink::Warning, "Warning"),
                    Some(BlockQuoteKind::Caution) => (Ink::Caution, "Caution"),
                };
                self.enter(Around::Quote(ink));
                if !name.is_empty() {
                    self.open(at);
                    self.bold += 1;
                    self.push(name, at, ink);
                    self.bold -= 1;
                    // (Right over what it says.)
                    self.loose = false;
                    self.end_text();
                }
            }
            Tag::List(first) => {
                self.doc.lists.push(0);
                let id = self.doc.lists.len() as u32 - 1;
                self.lists.push(List { id, next: first });
            }
            Tag::Item => self.start_item(),
            Tag::FootnoteDefinition(name) => {
                self.enter(Around::Foot);
                self.foot = Some(name.into_string());
            }
            Tag::Table(aligns) => {
                self.text_at = at;
                self.table = Some(Table {
                    aligns,
                    cells: Vec::new(),
                    rows: Vec::new(),
                });
            }
            _ => {}
        }
    }

    fn start_item(&mut self) {
        let deep = self.lists.len();
        let Some(list) = self.lists.last_mut() else {
            return;
        };
        let marker = match &mut list.next {
            Some(number) => {
                let marker = format!("{number}.");
                *number = number.saturating_add(1);
                marker
            }
            None => ["\u{2022}", "\u{25e6}", "\u{25aa}"][(deep - 1) % 3].to_owned(),
        };
        let id = list.id;
        let wide = marker.chars().count() as u16;
        if let Some(widest) = self.doc.lists.get_mut(id as usize) {
            *widest = wide.max(*widest);
        }
        let from = self.doc.said.len() as u32;
        self.doc.said.push_str(&marker);
        self.enter(Around::Item {
            list: id,
            marker: (from, self.doc.said.len() as u32),
            done: None,
        });
        self.begun += 1;
    }

    fn end(&mut self, tag: TagEnd, at: usize) {
        match tag {
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Paragraph | TagEnd::Heading(_) => self.end_text(),
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::HtmlBlock => {
                self.html = false;
                // (The end of its last line is the end of it.)
                if self.doc.said.ends_with('\n') && self.has_text() {
                    self.doc.said.pop();
                    if let Some(last) = self.doc.runs.last_mut() {
                        last.to -= 1;
                    }
                }
                self.close(Kind::Written);
            }
            TagEnd::BlockQuote(_) => {
                self.end_text();
                self.leave();
            }
            TagEnd::Item => {
                self.end_text();
                if self.begun > 0 {
                    // (There is nothing in it, but there it is.)
                    self.open(at);
                    self.end_text();
                }
                self.leave();
            }
            TagEnd::List(_) => {
                self.end_text();
                self.lists.pop();
            }
            TagEnd::FootnoteDefinition => {
                if self.foot.is_some() {
                    self.text(at);
                }
                self.end_text();
                self.leave();
            }
            TagEnd::TableCell => {
                let cell = self.shut();
                if let (Some(table), Some(cell)) = (&mut self.table, cell) {
                    table.cells.push(cell);
                    if let Some(row) = table.rows.last_mut() {
                        row.1 = table.cells.len() as u32;
                    }
                }
            }
            TagEnd::Table => {
                let at = self.text_at;
                if let Some(table) = self.table.take() {
                    self.block(Kind::Table(Box::new(table)), at, false);
                }
            }
            _ => {}
        }
    }

    /// Whether anything was put in the text that is being put together.
    fn has_text(&self) -> bool {
        self.text
            .is_some_and(|open| self.doc.runs.len() as u32 > open.runs.0)
    }

    fn end_code(&mut self) {
        let Some(code) = self.code.take() else { return };
        self.open(self.text_at);
        let text = code.text.strip_suffix('\n').unwrap_or(&code.text);
        let mut inker = Inker::new(&code.file);
        let mut parts = code.parts.iter().peekable();
        let mut part = (0, self.text_at);
        let mut from = 0;
        for line in text.split_inclusive('\n') {
            while let Some(next) = parts.next_if(|next| next.0 <= from) {
                part = *next;
            }
            let at = part.1 + (from - part.0);
            let bare = line.strip_suffix('\n').unwrap_or(line);
            let mut to = 0;
            for (range, ink) in inker.line(bare) {
                let ink = match ink {
                    ink::Ink::Comment => Ink::Comment,
                    ink::Ink::Quoted => Ink::Quoted,
                    ink::Ink::Number => Ink::Number,
                    ink::Ink::Word => Ink::Word,
                };
                if range.start >= to && range.end <= bare.len() {
                    self.push(&bare[to..range.start], at + to, Ink::Text);
                    self.push(&bare[range.clone()], at + range.start, ink);
                    to = range.end;
                }
            }
            self.push(&line[to..], at + to, Ink::Text);
            from += line.len();
        }
        self.close(Kind::Code);
    }

    // ---- a picture ---------------------------------------------------------------

    /// A picture is a line that says so: what it is called, and where it is.
    /// (In a link it goes where that goes, unless it can be looked at here.)
    fn start_picture(&mut self, to: &str, at: usize) {
        self.broken = true;
        let own = matches!(leads(to), Leads::File(_)) || self.links.is_empty();
        let link = if own {
            self.link_to(to)
        } else {
            self.links.last().copied().unwrap_or(0)
        };
        self.links.push(link);
        self.push("\u{25a3} ", at, Ink::Marker);
        self.picture = Some(Picture {
            to: to.to_owned(),
            deep: 0,
            named: false,
        });
    }

    fn end_picture(&mut self, at: usize) {
        let Some(picture) = self.picture.take() else {
            return;
        };
        let place = match leads(&picture.to) {
            Leads::Web(_) => "a picture on the web, not loaded".to_owned(),
            // (One that is within its address, or says too much to be one.)
            _ if picture.to.len() > 200 => "a picture that cannot be shown".to_owned(),
            _ => picture.to,
        };
        if picture.named {
            self.push("  ", at, Ink::Faint);
        }
        self.push(&place, at, Ink::Html);
        self.links.pop();
        self.broken = true;
    }
}

/// The web addresses written out in a word, each with where it is in that.
/// (Of very many without a space between them, the first few.)
fn addresses(word: &str, mut each: impl FnMut(Range<usize>, String)) {
    const MOST: usize = 16;
    let chars: Vec<char> = word.chars().collect();
    let places: Vec<usize> = word.char_indices().map(|(at, _)| at).collect();
    let place = |n: usize| places.get(n).copied().unwrap_or(word.len());
    let row = links::Row {
        cells: chars.clone(),
        wrapped: false,
    };
    let signs = (0..chars.len()).filter(|n| {
        let here = &chars[*n..];
        here.starts_with(&[':', '/', '/']) || here.starts_with(&['w', 'w', 'w', '.'])
    });
    let mut to = 0;
    for n in signs.take(MOST) {
        if n < to {
            continue;
        }
        let link = links::find(0, n, |at| (at == 0).then(|| row.clone()));
        if let Some(link) = link
            && let Some(span) = link.spans.first()
        {
            to = usize::from(span.end);
            each(place(usize::from(span.start))..place(to), link.target);
        }
    }
}

/// The name of a file in the language that code says it is in: by that its
/// colours are told (see `changes::ink`).
fn file_for(lang: &str) -> String {
    let lang = lang
        .split(|c: char| c.is_whitespace() || ",{}".contains(c))
        .find(|word| !word.is_empty())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let kind = match lang.as_str() {
        "rust" => "rs",
        "python" | "python3" => "py",
        "javascript" | "node" => "js",
        "typescript" => "ts",
        "shell" | "zsh" | "console" | "shellsession" | "shell-session" => "sh",
        "golang" => "go",
        "kotlin" => "kt",
        "ruby" => "rb",
        "yml" => "yaml",
        "c++" => "cpp",
        "c#" | "csharp" => "cs",
        "objective-c" | "objc" => "m",
        "docker" => "dockerfile",
        "make" => "makefile",
        "markup" => "html",
        other => other,
    };
    format!("x.{kind}")
}
