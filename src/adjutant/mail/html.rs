//! The text of a mail that came as a web page.
//!
//! No page is made of it: tags are read one after the other, and all that is kept is
//! text, where lines end, what is quoted, and where a link leads that says something
//! else. Scripts and styles are dropped. What a page keeps from being seen is left out
//! with a word in its place: it is not to be read by a model behind the reader's back. For
//! that it is followed what each piece of text would look like, as far as there is a usual
//! way to hide one (`Look`): not shown, of no size, far off the page, or in the colour of
//! the ground it is on.
//!
//! Whatever the page is, the work has an end: every step is counted, and after so many of
//! them the rest is left out.

use std::{collections::HashMap, sync::OnceLock};

/// How much of a page is read, how deep, and how much text is made of it, in bytes.
const PAGE_MOST: usize = 2 << 20;
const DEPTH_MOST: usize = 256;
const TEXT_MOST: usize = 400_000;
/// The longest a link is written out.
const LINK_MOST: usize = 300;
/// How many steps are made in all: characters read again, tags and rules looked at. A
/// large page of a shop takes some hundred thousand.
const WORK_MOST: usize = 12_000_000;
const ATTRIBUTES_MOST: usize = 200;
const RULES_MOST: usize = 2_000;

/// What stands where something was that a reader of the page would not see.
pub const HIDDEN: &str = "[hidden text left out]";
const REST: &str = "[the rest of this page left out]";

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Plain,
    /// All in it is quoted, or kept as it is written.
    Quote,
    Verbatim,
    /// It ends with the next of its kind, whether or not it was closed.
    Paragraph,
    Item,
    Cell,
    Row,
    /// Paragraphs and cells do not reach out of these.
    Box,
    Link,
}

/// A colour, if it is known which.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Colour {
    Is([u8; 3]),
    /// Nothing is seen in it.
    None,
    /// A picture, or a colour by a name that is not known here.
    Unknown,
}

/// How a piece of text looks that stands here, as far as it could not be seen.
#[derive(Clone, Copy)]
struct Look {
    /// It is not shown, with all that is in it.
    gone: bool,
    /// These an element in it can change again.
    invisible: bool,
    tiny: bool,
    ink: Colour,
    ground: Colour,
}

impl Look {
    const PLAIN: Self = Self {
        gone: false,
        invisible: false,
        tiny: false,
        ink: Colour::Is([0; 3]),
        ground: Colour::Is([255; 3]),
    };

    fn is_seen(&self) -> bool {
        let alike = match (self.ink, self.ground) {
            (Colour::None, _) => true,
            (Colour::Is(ink), Colour::Is(ground)) => {
                let apart = ink
                    .iter()
                    .zip(ground)
                    .map(|(a, b)| u32::from(a.abs_diff(b)));
                apart.sum::<u32>() < 60
            }
            _ => false,
        };
        !(self.gone || self.invisible || self.tiny || alike)
    }

    /// The look inside an element for which this is declared.
    fn with(mut self, declared: &Declared) -> Self {
        let get = |name: &str| declared.0.get(name).map(|(value, _)| value.as_str());
        let is_none = |name: &str| {
            get(name)
                .and_then(size)
                .is_some_and(|size| size.pixels() == Some(0.0))
        };
        let clipped = ["overflow", "overflow-x", "overflow-y"].iter().any(|name| {
            get(name).is_some_and(|how| how.contains("hidden") || how.contains("clip"))
        });
        let flat = ["height", "max-height", "width", "max-width"]
            .iter()
            .any(|name| is_none(name));
        let far = |name: &str| {
            let pixels = get(name).and_then(size).and_then(Size::pixels);
            pixels.is_some_and(|n| n <= -500.0 || n >= 5_000.0)
        };
        let places = [
            "left",
            "right",
            "top",
            "bottom",
            "text-indent",
            "margin-left",
            "margin-top",
        ];
        self.gone |= get("display") == Some("none")
            || get("opacity")
                .and_then(size)
                .is_some_and(|size| match size {
                    Size::Part(part) => part < 0.05,
                    Size::Pixels(number) => number < 0.05,
                })
            || (flat && clipped)
            || places.iter().any(|name| far(name))
            || get("transform").is_some_and(moved_away)
            || get("clip")
                .is_some_and(|clip| clip.starts_with("rect(") && numbers(clip).all(|n| n <= 1.0))
            || get("clip-path")
                .is_some_and(|clip| clip.starts_with("inset(") && numbers(clip).any(|n| n >= 50.0));
        match get("visibility") {
            Some("hidden" | "collapse") => self.invisible = true,
            Some("visible") => self.invisible = false,
            _ => {}
        }
        // (`12px/1.5 Arial`: the size is before the slash.)
        let short = get("font").and_then(|font| {
            font.split_whitespace()
                .find_map(|word| size(word.split('/').next()?))
        });
        match get("font-size").and_then(size).or(short) {
            // Nobody reads letters of a point or two; and a part of none is none.
            Some(Size::Pixels(pixels)) => self.tiny = pixels <= 2.0,
            Some(Size::Part(part)) => self.tiny |= part < 0.2,
            None if get("font-size").is_some_and(|size| size != "inherit") => self.tiny = false,
            None => {}
        }
        for name in ["color", "-webkit-text-fill-color"] {
            if let Some(ink) = get(name).filter(|ink| *ink != "inherit") {
                self.ink = colour(ink);
            }
        }
        for name in ["background", "background-color"] {
            let Some(ground) = get(name) else {
                continue;
            };
            let painted = ground.contains("url(") || ground.contains("gradient");
            let named = ground
                .split(' ')
                .map(colour)
                .find(|c| matches!(c, Colour::Is(_)));
            match named {
                _ if painted => self.ground = Colour::Unknown,
                Some(ground) => self.ground = ground,
                // (What lets the ground behind it through changes nothing.)
                None if ["none", "transparent", "inherit", "initial"].contains(&ground) => {}
                None if colour(ground) == Colour::None => {}
                None => self.ground = Colour::Unknown,
            }
        }
        self
    }
}

/// A length: in points of the screen, or as a part of what it would be.
#[derive(Clone, Copy)]
enum Size {
    Pixels(f32),
    Part(f32),
}

impl Size {
    fn pixels(self) -> Option<f32> {
        match self {
            Self::Pixels(pixels) => Some(pixels),
            Self::Part(part) => (part == 0.0).then_some(0.0),
        }
    }
}

fn size(text: &str) -> Option<Size> {
    let text = text.trim();
    let end = text.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c)));
    let (number, unit) = text.split_at(end.unwrap_or(text.len()));
    let number: f32 = number.parse().ok().filter(|n: &f32| n.is_finite())?;
    Some(match unit.trim() {
        "" | "px" => Size::Pixels(number),
        "pt" => Size::Pixels(number * 4.0 / 3.0),
        "pc" | "rem" => Size::Pixels(number * 16.0),
        "mm" => Size::Pixels(number * 3.8),
        "cm" => Size::Pixels(number * 38.0),
        "in" => Size::Pixels(number * 96.0),
        "em" | "ex" | "ch" => Size::Part(number),
        "%" | "vw" | "vh" => Size::Part(number / 100.0),
        _ => return None,
    })
}

fn numbers(text: &str) -> impl Iterator<Item = f32> {
    let parts = text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'));
    parts.filter_map(|part| part.parse().ok())
}

fn moved_away(transform: &str) -> bool {
    transform.split(')').any(|one| match one.split_once('(') {
        Some((how, by)) if how.contains("translate") => numbers(by).any(|n| n.abs() >= 500.0),
        Some((how, by)) if how.contains("scale") => numbers(by).any(|n| n == 0.0),
        _ => false,
    })
}

fn colour(text: &str) -> Colour {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        let digits: Option<Vec<u8>> = hex.chars().map(|c| Some(c.to_digit(16)? as u8)).collect();
        return match digits.as_deref() {
            Some([r, g, b] | [r, g, b, _]) => Colour::Is([r * 17, g * 17, b * 17]),
            Some([a, b, c, d, e, f, ..]) => Colour::Is([a * 16 + b, c * 16 + d, e * 16 + f]),
            _ => Colour::Unknown,
        };
    }
    if text.starts_with("rgb") {
        let of: Vec<f32> = numbers(text).collect();
        let part = |n: f32| if text.contains('%') { n * 2.55 } else { n } as u8;
        return match of[..] {
            [_, _, _, alpha] if alpha < 0.05 => Colour::None,
            [r, g, b, ..] => Colour::Is([part(r), part(g), part(b)]),
            _ => Colour::Unknown,
        };
    }
    match text {
        "transparent" => Colour::None,
        "white" => Colour::Is([255; 3]),
        "black" | "windowtext" => Colour::Is([0; 3]),
        "whitesmoke" => Colour::Is([245; 3]),
        "snow" | "ivory" | "floralwhite" => Colour::Is([255, 252, 248]),
        "gray" | "grey" => Colour::Is([128; 3]),
        "silver" => Colour::Is([192; 3]),
        "red" => Colour::Is([255, 0, 0]),
        "yellow" => Colour::Is([255, 255, 0]),
        "green" => Colour::Is([0, 128, 0]),
        "blue" => Colour::Is([0, 0, 255]),
        "navy" => Colour::Is([0, 0, 128]),
        _ => Colour::Unknown,
    }
}

/// What is declared for an element, each by its name; and whether it is said to be more
/// important than what is said later.
#[derive(Clone, Default)]
struct Declared(HashMap<String, (String, bool)>);

/// Those that say whether a text can be seen.
const TELLING: &[&str] = &[
    "display",
    "visibility",
    "opacity",
    "font",
    "font-size",
    "color",
    "-webkit-text-fill-color",
    "background",
    "background-color",
    "height",
    "max-height",
    "width",
    "max-width",
    "overflow",
    "overflow-x",
    "overflow-y",
    "left",
    "right",
    "top",
    "bottom",
    "text-indent",
    "margin-left",
    "margin-top",
    "transform",
    "clip",
    "clip-path",
];

impl Declared {
    /// `display: none; color: #fff !important`, without its comments, and with what is
    /// written in numbers as the letters they stand for.
    fn read(style: &str) -> Self {
        let mut all = Self::default();
        let style = letters(&without_comments(style)).to_ascii_lowercase();
        for one in apart(&style, ';') {
            let Some((name, value)) = one.split_once(':') else {
                continue;
            };
            let name = name.trim();
            if !TELLING.contains(&name) {
                continue;
            }
            let (value, important) = match value.split_once('!') {
                Some((value, how)) => (value, how.trim() == "important"),
                None => (value, false),
            };
            let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
            all.put(name, value, important);
        }
        all
    }

    fn put(&mut self, name: &str, value: String, important: bool) {
        let stays = self
            .0
            .get(name)
            .is_some_and(|(_, before)| *before && !important);
        if !stays {
            self.0.insert(name.to_owned(), (value, important));
        }
    }

    /// What is said later on top of this.
    fn then(&mut self, other: &Self) {
        for (name, (value, important)) in &other.0 {
            self.put(name, value.clone(), *important);
        }
    }
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        rest = rest[at + 2..]
            .split_once("*/")
            .map_or("", |(_, after)| after);
    }
    out + rest
}

/// `\64 isplay` is `display`.
fn letters(css: &str) -> String {
    if !css.contains('\\') {
        return css.to_owned();
    }
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut code = 0;
        let mut digits = 0;
        while let Some(digit) = chars
            .peek()
            .and_then(|c| c.to_digit(16))
            .filter(|_| digits < 6)
        {
            code = code * 16 + digit;
            digits += 1;
            chars.next();
        }
        if digits > 0 {
            out.extend(char::from_u32(code));
            chars.next_if(|c| c.is_whitespace());
        } else {
            out.extend(chars.next());
        }
    }
    out
}

/// The parts of a text between signs of a kind, but for those in brackets or quoted.
fn apart(text: &str, sign: char) -> Vec<&str> {
    let (mut parts, mut from) = (Vec::new(), 0);
    let (mut deep, mut quote) = (0usize, None);
    for (at, c) in text.char_indices() {
        match quote {
            Some(mark) if c == mark => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '(' => deep += 1,
            None if c == ')' => deep = deep.saturating_sub(1),
            None if c == sign && deep == 0 => {
                parts.push(&text[from..at]);
                from = at + c.len_utf8();
            }
            None => {}
        }
    }
    parts.push(&text[from..]);
    parts
}

/// One step of a selector: `td.note`, by its tag, its classes and its id.
#[derive(Default)]
struct Step {
    tag: Option<String>,
    classes: Vec<String>,
    id: Option<String>,
}

impl Step {
    /// None if there is more in it than that.
    fn read(text: &str) -> Option<Self> {
        let mut step = Self::default();
        let end = text.find(['.', '#']).unwrap_or(text.len());
        let (tag, mut rest) = text.split_at(end);
        step.tag = Some(tag)
            .filter(|tag| !tag.is_empty() && *tag != "*")
            .map(str::to_owned);
        while let Some(kind) = rest.chars().next() {
            let end = rest[1..].find(['.', '#']).map_or(rest.len(), |at| at + 1);
            let name = rest[1..end].to_owned();
            match kind {
                '.' => step.classes.push(name),
                _ => step.id = Some(name),
            }
            rest = &rest[end..];
        }
        let fine = |name: &String| {
            let is = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
            !name.is_empty() && name.chars().all(is)
        };
        let names = step.tag.iter().chain(&step.classes).chain(&step.id);
        names.into_iter().all(fine).then_some(step)
    }

    fn is(&self, tag: &str, classes: &str, id: &str) -> bool {
        self.tag
            .as_ref()
            .is_none_or(|its| its.eq_ignore_ascii_case(tag))
            && self
                .id
                .as_ref()
                .is_none_or(|its| its.eq_ignore_ascii_case(id))
            && self.classes.iter().all(|its| {
                classes
                    .split_ascii_whitespace()
                    .any(|one| one.eq_ignore_ascii_case(its))
            })
    }
}

/// A rule of the page's own style sheet: for what is in what, the innermost last.
struct Rule {
    steps: Vec<Step>,
    says: usize,
}

/// The style sheets of a page, as far as they can hide something.
#[derive(Default)]
struct Sheet {
    says: Vec<Declared>,
    /// By the class, the id or the tag of the innermost step; those without any under
    /// the empty name.
    rules: HashMap<String, Vec<Rule>>,
    count: usize,
    /// A ground is painted by a rule that is not understood: no telling what is in its
    /// colour.
    painted: bool,
}

impl Sheet {
    fn read(&mut self, css: &str) {
        let css = without_comments(css)
            .replace("<!--", " ")
            .replace("-->", " ");
        self.rules(&letters(&css).to_ascii_lowercase(), 0);
    }

    fn rules(&mut self, css: &str, deep: usize) {
        let mut rest = css;
        while let Some(open) = rest.find('{') {
            let (head, after) = (rest[..open].trim(), &rest[open + 1..]);
            let end = closing(after);
            let (body, next) = (&after[..end], after.get(end + 1..).unwrap_or_default());
            rest = next;
            // (`@import x; .a`)
            let head = head.rsplit(';').next().unwrap_or(head).trim();
            if let Some(at) = head.strip_prefix('@') {
                // (What is only for a screen of another size, or for paper, is not for us.)
                let of_all = at.starts_with("media") && !at.contains(['(', ',']);
                if of_all && (at.contains("all") || at.contains("screen")) && deep < 4 {
                    self.rules(body, deep + 1);
                }
                continue;
            }
            let says = Declared::read(body);
            if says.0.is_empty() || self.count >= RULES_MOST {
                self.painted |= self.count >= RULES_MOST;
                continue;
            }
            self.says.push(says);
            for selector in head.split(',') {
                self.rule(selector);
            }
        }
    }

    /// (Of the last that was read.)
    fn rule(&mut self, selector: &str) {
        self.count += 1;
        let says = self.says.len() - 1;
        let selector = selector.replace('>', " ");
        let steps: Option<Vec<Step>> = selector.split_whitespace().map(Step::read).collect();
        let Some(steps) = steps.filter(|steps| !steps.is_empty() && steps.len() <= 8) else {
            // (`a:hover` is not how it looks; what has more to it is not followed.)
            let paints = |name: &str| self.says[says].0.contains_key(name);
            self.painted |=
                !selector.contains(':') && (paints("background") || paints("background-color"));
            return;
        };
        let last = steps.last();
        let name = last.and_then(|step| {
            let id = step.id.as_ref().map(|id| format!("#{id}"));
            let class = step.classes.first().map(|class| format!(".{class}"));
            id.or(class).or(step.tag.clone())
        });
        self.rules
            .entry(name.unwrap_or_default())
            .or_default()
            .push(Rule { steps, says });
    }
}

/// Where a block ends that has begun.
fn closing(css: &str) -> usize {
    let mut deep = 1usize;
    for (at, b) in css.bytes().enumerate() {
        match b {
            b'{' => deep += 1,
            b'}' => deep -= 1,
            _ => {}
        }
        if deep == 0 {
            return at;
        }
    }
    css.len()
}

struct Open<'a> {
    name: &'a str,
    what: What,
    classes: String,
    id: String,
    /// How it looked outside.
    outside: Look,
}

struct Page<'a> {
    open: Vec<Open<'a>>,
    /// Tags opened beyond the depth that is followed.
    beyond: usize,
    out: String,
    /// Line breaks and a space that are due before the next word.
    breaks: usize,
    space: bool,
    quotes: usize,
    verbatim: usize,
    look: Look,
    sheet: Sheet,
    /// The last that was written is the word for something hidden.
    left_out: bool,
    /// Where the link leads that is open, and where its text began.
    link: Option<(String, usize)>,
    work: usize,
}

pub fn text(page: &str) -> String {
    let page = super::first(page, PAGE_MOST);
    let mut made = Page {
        open: Vec::new(),
        beyond: 0,
        out: String::new(),
        breaks: 0,
        space: false,
        quotes: 0,
        verbatim: 0,
        look: Look::PLAIN,
        sheet: Sheet::default(),
        left_out: false,
        link: None,
        work: 0,
    };
    made.read(page);
    made.end_link();
    if made.is_enough() {
        made.breaks = 2;
        made.put(REST);
    }
    made.out
}

impl<'a> Page<'a> {
    fn is_enough(&self) -> bool {
        self.work >= WORK_MOST
    }

    fn read(&mut self, page: &'a str) {
        let mut rest = page;
        while !rest.is_empty() && self.out.len() < TEXT_MOST && !self.is_enough() {
            let Some(at) = rest.find('<') else {
                self.words(rest);
                return;
            };
            self.words(&rest[..at]);
            self.work += at + 8;
            rest = &rest[at..];
            let after = &rest[1..];
            let begins = after.as_bytes().first().copied().unwrap_or(b' ');
            if let Some(comment) = after.strip_prefix("!--") {
                rest = past_comment(comment);
                self.work += after.len() - rest.len();
            } else if begins == b'!' || begins == b'?' {
                rest = after.find('>').map_or("", |end| &after[end + 1..]);
            } else if begins == b'/' {
                let end = after.find('>').unwrap_or(after.len());
                self.close(name(&after[1..end]));
                rest = after.get(end + 1..).unwrap_or_default();
            } else if begins.is_ascii_alphabetic() {
                let Some(tag) = Tag::read(after) else {
                    return;
                };
                self.work += after.len() - tag.rest.len();
                rest = tag.rest;
                if tag.is("style") {
                    let (css, after) = until(rest, "style");
                    self.work += css.len() * 4;
                    self.sheet.read(css);
                    rest = after;
                    continue;
                }
                // (A field has text in it, and no tags.)
                if tag.is("textarea") {
                    let (text, after) = until(rest, "textarea");
                    self.words(text);
                    rest = after;
                    continue;
                }
                let dropped = [
                    "script", "title", "template", "svg", "math", "object", "iframe", "select",
                    "audio", "video", "canvas",
                ];
                match dropped.iter().find(|name| tag.is(name)) {
                    Some(name) if !tag.closed => {
                        let (inside, after) = until(rest, name);
                        self.work += inside.len();
                        rest = after;
                    }
                    Some(_) => {}
                    None => self.start(&tag),
                }
            } else {
                self.words("<");
                rest = after;
            }
        }
    }

    fn start(&mut self, tag: &Tag<'a>) {
        let is = |names: &[&str]| names.iter().any(|name| tag.is(name));
        let has = tag.attributes();
        let value = |wanted: &str| {
            let its = has
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(wanted));
            its.map(|(_, value)| *value)
        };
        match () {
            () if tag.is("br") => {
                self.breaks = (self.breaks + 1).min(2);
                return;
            }
            () if tag.is("hr") => return self.line(2),
            () if tag.is("img") => {
                let text = value("alt").unwrap_or_default();
                if !text.trim().is_empty() && text.len() <= 200 {
                    self.words(&format!(" {} ", text.trim()));
                }
                return;
            }
            // (None of these has anything in it.)
            () if is(&[
                "meta", "link", "input", "area", "base", "col", "embed", "source", "track", "wbr",
                "param",
            ]) =>
            {
                return;
            }
            () => {}
        }
        let class = value("class").unwrap_or_default();
        let id = value("id").unwrap_or_default();
        let what = match () {
            () if is(&["blockquote"]) => What::Quote,
            () if is(&["pre", "xmp", "listing"]) => What::Verbatim,
            () if is(&["p"]) => What::Paragraph,
            () if is(&["li", "dt", "dd"]) => What::Item,
            () if is(&["td", "th"]) => What::Cell,
            () if is(&["tr"]) => What::Row,
            () if is(&["a"]) => What::Link,
            () if is(BOXES) => What::Box,
            () => What::Plain,
        };
        // What HTML closes by itself when this begins.
        match what {
            What::Item => self.ends_before(What::Item, &["ul", "ol", "dl"]),
            What::Cell => self.ends_before(What::Cell, &["table"]),
            What::Row => self.ends_before(What::Row, &["table"]),
            // (One in another, whatever is between: that one is over.)
            What::Link => self.end_link(),
            _ => {}
        }
        if !matches!(what, What::Plain | What::Link) {
            self.ends_before(What::Paragraph, BOXES);
        }
        match what {
            What::Quote | What::Verbatim | What::Paragraph => self.line(2),
            What::Item | What::Row => self.line(1),
            What::Box => self.line(if tag.is_heading() { 2 } else { 1 }),
            What::Cell => self.space = true,
            What::Plain | What::Link => {}
        }
        // (The mark that plain mail has, for what puts the two apart.)
        if class.contains("gmail_signature") && !class.contains("prefix") {
            self.line(1);
            self.words("--");
            self.line(1);
        }
        if self.open.len() >= DEPTH_MOST {
            self.beyond += 1;
            return;
        }
        let outside = self.look;
        self.look = self.looks(tag, class, id, &has);
        self.open.push(Open {
            name: tag.name,
            what,
            classes: super::first(class, 500).to_owned(),
            id: super::first(id, 100).to_owned(),
            outside,
        });
        match what {
            What::Quote => self.quotes += 1,
            What::Verbatim => self.verbatim += 1,
            What::Item if self.look.is_seen() => self.words("- "),
            What::Link => {
                let to = value("href").unwrap_or_default().to_owned();
                self.link = Some((to, self.out.len()));
            }
            _ => {}
        }
    }

    /// How what is in an element looks.
    fn looks(&mut self, tag: &Tag, class: &str, id: &str, has: &[(&str, &str)]) -> Look {
        let mut look = self.look;
        if look.gone {
            return look;
        }
        // What the page's own sheet says, in its order.
        let mut matching: Vec<usize> = Vec::new();
        if self.sheet.count > 0 {
            let classes = class.split_ascii_whitespace().take(20);
            let names = classes.map(|class| format!(".{}", class.to_ascii_lowercase()));
            let id_name = (!id.is_empty()).then(|| format!("#{}", id.to_ascii_lowercase()));
            let others = [tag.name.to_ascii_lowercase(), String::new()];
            for name in names.chain(id_name).chain(others) {
                for rule in self.sheet.rules.get(&name).into_iter().flatten() {
                    self.work += 4;
                    if is_for(rule, tag.name, class, id, &self.open, &mut self.work) {
                        matching.push(rule.says);
                    }
                }
            }
            matching.sort_unstable();
            matching.dedup();
        }
        let mut declared = Declared::default();
        // (The old way comes before both.)
        for (name, value) in has {
            let value = value.trim().to_ascii_lowercase();
            match name.to_ascii_lowercase().as_str() {
                "bgcolor" => declared.put("background-color", hashed(&value), false),
                "background" => declared.put("background", format!("url({value})"), false),
                "color" if tag.is("font") => declared.put("color", hashed(&value), false),
                "text" if tag.is("body") => declared.put("color", hashed(&value), false),
                "hidden" => declared.put("display", "none".into(), false),
                _ => {}
            }
        }
        for says in matching {
            declared.then(&self.sheet.says[says]);
        }
        let style = has
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("style"));
        if let Some((_, style)) = style {
            self.work += style.len() * 2;
            declared.then(&Declared::read(&entities(style)));
        }
        if self.sheet.painted {
            look.ground = Colour::Unknown;
        }
        match declared.0.is_empty() {
            true => look,
            false => look.with(&declared),
        }
    }

    /// Close the nearest of a kind, with all that is open in it, unless there is a wall
    /// before it.
    fn ends_before(&mut self, what: What, walls: &[&str]) {
        let is_wall = |open: &Open| {
            walls
                .iter()
                .any(|wall| open.name.eq_ignore_ascii_case(wall))
        };
        let at = self
            .open
            .iter()
            .rposition(|open| open.what == what || is_wall(open));
        self.work += (self.open.len() - at.unwrap_or(0)) * 4;
        if let Some(at) = at.filter(|at| self.open[*at].what == what && self.beyond == 0) {
            self.shut(at);
        }
    }

    fn close(&mut self, name: &str) {
        if name.eq_ignore_ascii_case("br") {
            self.breaks = (self.breaks + 1).min(2);
            return;
        }
        if self.beyond > 0 {
            self.beyond -= 1;
            return;
        }
        let is_it = |open: &Open| open.name.eq_ignore_ascii_case(name);
        let at = self.open.iter().rposition(is_it);
        self.work += self.open.len() - at.unwrap_or(0);
        if let Some(at) = at {
            self.shut(at);
        }
    }

    fn shut(&mut self, to: usize) {
        while self.open.len() > to {
            let Some(open) = self.open.pop() else {
                return;
            };
            match open.what {
                What::Quote | What::Verbatim | What::Paragraph => self.line(2),
                What::Item | What::Row | What::Box => self.line(1),
                What::Cell => self.space = true,
                What::Link => self.end_link(),
                What::Plain => {}
            }
            self.quotes -= usize::from(open.what == What::Quote);
            self.verbatim -= usize::from(open.what == What::Verbatim);
            self.look = open.outside;
        }
    }

    fn line(&mut self, breaks: usize) {
        if !self.look.gone {
            self.breaks = self.breaks.max(breaks);
        }
    }

    fn words(&mut self, text: &str) {
        if self.beyond > 0 || text.is_empty() {
            return;
        }
        self.work += text.len();
        let text = super::first(text, TEXT_MOST.saturating_sub(self.out.len()));
        let text = entities(text);
        if !self.look.is_seen() {
            // (Once for all that is hidden there; and not for the spaces that shops have
            // after the first line of a mail.)
            if !self.left_out && text.contains(char::is_alphanumeric) {
                self.space = true;
                self.put(HIDDEN);
                (self.space, self.left_out) = (true, true);
            }
            return;
        }
        if self.verbatim > 0 {
            for (n, line) in text.split('\n').enumerate() {
                if n > 0 {
                    self.breaks += 1;
                }
                if !line.trim().is_empty() {
                    self.put(line.trim_end_matches('\r'));
                }
            }
            return;
        }
        // (A space that does not break is a space here, but one of its own.)
        let is_space = |c: char| c.is_ascii_whitespace();
        if text.starts_with(is_space) {
            self.space = true;
        }
        let mut words = text
            .split(is_space)
            .filter(|word| !word.is_empty())
            .peekable();
        while let Some(word) = words.next() {
            self.put(word);
            if words.peek().is_some() || text.ends_with(is_space) {
                self.space = true;
            }
        }
    }

    /// Write a word, after the breaks or the space that are due.
    fn put(&mut self, word: &str) {
        let new = self.out.is_empty() || self.breaks > 0;
        if !self.out.is_empty() {
            for _ in 0..self.breaks.min(3) {
                self.out.push('\n');
            }
        }
        if new {
            for _ in 0..self.quotes.min(5) {
                self.out.push_str("> ");
            }
        } else if self.space && !self.out.ends_with(' ') {
            self.out.push(' ');
        }
        self.breaks = 0;
        self.space = false;
        self.left_out = false;
        self.out.push_str(word);
    }

    /// A link is over: say where it leads, if its text does not.
    fn end_link(&mut self) {
        let Some((to, from)) = self.link.take() else {
            return;
        };
        let shown = self.out.get(from..).unwrap_or_default().trim();
        let to = entities(&to);
        let to: String = to
            .chars()
            .filter(|c| !c.is_whitespace() && !c.is_control())
            .collect();
        let lower = to.to_ascii_lowercase();
        let leads = ["http://", "https://", "mailto:", "tel:", "ftp://"];
        if shown.is_empty() || !leads.iter().any(|start| lower.starts_with(start)) {
            return;
        }
        if bare(shown) != bare(&to) {
            let space = std::mem::replace(&mut self.space, true);
            let breaks = std::mem::take(&mut self.breaks);
            self.put(&format!("({})", super::cut(&to, LINK_MOST)));
            self.space = space;
            self.breaks = breaks;
        }
    }
}

/// Whether a rule is for an element that begins now, in all that is open.
fn is_for(rule: &Rule, tag: &str, class: &str, id: &str, open: &[Open], work: &mut usize) -> bool {
    let Some((last, before)) = rule.steps.split_last() else {
        return false;
    };
    if !last.is(tag, class, id) {
        return false;
    }
    let mut outer = open.iter().rev();
    before.iter().rev().all(|step| {
        outer.any(|open| {
            *work += 2;
            step.is(open.name, &open.classes, &open.id)
        })
    })
}

/// `ffffff`, as the old way has it, is `#ffffff`.
fn hashed(colour: &str) -> String {
    let is_hex = colour.len() == 6 && colour.chars().all(|c| c.is_ascii_hexdigit());
    match is_hex {
        true => format!("#{colour}"),
        false => colour.to_owned(),
    }
}

/// What comes after a comment that has begun. As in a browser it may end at once, or with
/// a mark too many; and one that never ends takes the rest with it.
fn past_comment(comment: &str) -> &str {
    for at_once in [">", "->"] {
        if let Some(rest) = comment.strip_prefix(at_once) {
            return rest;
        }
    }
    let mut from = 0;
    while let Some(at) = comment[from..].find("--") {
        let after = &comment[from + at + 2..];
        for end in [">", "!>"] {
            if let Some(rest) = after.strip_prefix(end) {
                return rest;
            }
        }
        from += at + 1;
    }
    ""
}

const BOXES: &[&str] = &[
    "div",
    "table",
    "tbody",
    "thead",
    "tfoot",
    "ul",
    "ol",
    "dl",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "aside",
    "nav",
    "address",
    "center",
    "form",
    "fieldset",
    "figure",
    "body",
    "blockquote",
    "td",
    "th",
];

/// An address without what goes without saying.
fn bare(address: &str) -> String {
    let lower = address.trim().to_lowercase();
    let mut rest = lower.as_str();
    for start in ["mailto:", "tel:", "https://", "http://", "www."] {
        rest = rest.strip_prefix(start).unwrap_or(rest);
    }
    rest.trim_end_matches('/').replace(' ', "")
}

/// The name a tag begins with.
fn name(tag: &str) -> &str {
    let end = tag.find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>');
    &tag[..end.unwrap_or(tag.len())]
}

/// What is in an element that has only text in it, and what comes after its end.
fn until<'a>(rest: &'a str, name: &str) -> (&'a str, &'a str) {
    let mut from = 0;
    while let Some(at) = rest[from..].find("</") {
        let begins = from + at;
        let at = begins + 2;
        let is_it = (rest.as_bytes()[at..].get(..name.len()))
            .is_some_and(|its| its.eq_ignore_ascii_case(name.as_bytes()));
        if is_it {
            let after = rest[at..].find('>');
            return (
                &rest[..begins],
                after.map_or("", |end| &rest[at + end + 1..]),
            );
        }
        from = at;
    }
    (rest, "")
}

struct Tag<'a> {
    name: &'a str,
    /// What stands between the name and the end.
    inside: &'a str,
    /// It closes itself.
    closed: bool,
    rest: &'a str,
}

impl<'a> Tag<'a> {
    /// The tag a text begins with, after its `<`. None if it never ends.
    fn read(text: &'a str) -> Option<Self> {
        let name = name(text);
        let mut quote = None;
        // (A quotation mark begins a value only after `=`; one that is astray does not
        // take the rest of the page with it.)
        let mut before = b' ';
        for (at, b) in text.bytes().enumerate().skip(name.len()) {
            match quote {
                Some(mark) if b == mark => quote = None,
                Some(_) => {}
                None if b == b'>' => {
                    let inside = &text[name.len()..at];
                    return Some(Self {
                        name,
                        inside,
                        closed: inside.ends_with('/'),
                        rest: &text[at + 1..],
                    });
                }
                None if (b == b'"' || b == b'\'') && before == b'=' => quote = Some(b),
                None => {}
            }
            if !b.is_ascii_whitespace() {
                before = b;
            }
        }
        None
    }

    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    fn is_heading(&self) -> bool {
        let name = self.name.as_bytes();
        name.len() == 2 && name[0].eq_ignore_ascii_case(&b'h') && name[1].is_ascii_digit()
    }

    /// Its attributes with their values. (Of two of one name the first counts.)
    fn attributes(&self) -> Vec<(&'a str, &'a str)> {
        let mut all = Vec::new();
        let mut rest = self.inside;
        while all.len() < ATTRIBUTES_MOST {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
            let end = rest.find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '/');
            let name = &rest[..end.unwrap_or(rest.len())];
            rest = rest[name.len()..].trim_start();
            let mut value = "";
            if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_start();
                let mark = after.chars().next().filter(|c| *c == '"' || *c == '\'');
                (value, rest) = match mark {
                    Some(mark) => after[1..].split_once(mark).unwrap_or((&after[1..], "")),
                    None => {
                        let end = after.find(|c: char| c.is_ascii_whitespace());
                        after.split_at(end.unwrap_or(after.len()))
                    }
                };
            } else if name.is_empty() {
                break;
            }
            all.push((name, value));
        }
        all
    }
}

/// Text with its `&amp;` and `&#8217;` as the characters they are.
fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let known = end.and_then(|end| Some((entity(&rest[..end])?, end + 1)));
        match known.or_else(|| unended(rest)) {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

/// One without its semicolon, as `&nbsp` and `&#65` may be; and how long it is.
fn unended(rest: &str) -> Option<(char, usize)> {
    if !rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '#') {
        return None;
    }
    if let Some(number) = rest.strip_prefix('#') {
        let hex = number.starts_with(['x', 'X']);
        let is_digit = |c: char| {
            if hex {
                c.is_ascii_hexdigit()
            } else {
                c.is_ascii_digit()
            }
        };
        let from = usize::from(hex);
        let digits = number[from..]
            .chars()
            .take(8)
            .take_while(|c| is_digit(*c))
            .count();
        let end = 1 + from + digits;
        return (digits > 0).then(|| Some((entity(&rest[..end])?, end)))?;
    }
    // (Only those of old: `&notin` is one of its own that needs its end.)
    (2..=6).rev().find_map(|end| {
        let name = rest.get(..end)?;
        let found = entity(name)?;
        let old = ('\u{a0}'..='\u{ff}').contains(&found);
        (old || ["amp", "lt", "gt", "quot"].contains(&name)).then_some((found, end))
    })
}

/// The hundred of Latin-1 in their order.
const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg \
    macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 \
    iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave \
    Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc \
    Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc \
    euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave \
    uacute ucirc uuml yacute thorn yuml";

/// All of them by their names, put together once.
fn entity(name: &str) -> Option<char> {
    static ALL: OnceLock<HashMap<&'static str, char>> = OnceLock::new();
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    let all = ALL.get_or_init(|| {
        let latin = LATIN.split_ascii_whitespace().zip('\u{a0}'..='\u{ff}');
        latin.chain(OTHERS.iter().copied()).collect()
    });
    all.get(name).copied()
}

/// Those that mail has beside them.
const OTHERS: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("ndash", '\u{2013}'),
    ("mdash", '\u{2014}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("sbquo", '\u{201a}'),
    ("ldquo", '\u{201c}'),
    ("rdquo", '\u{201d}'),
    ("bdquo", '\u{201e}'),
    ("bull", '\u{2022}'),
    ("hellip", '\u{2026}'),
    ("euro", '\u{20ac}'),
    ("trade", '\u{2122}'),
    ("rarr", '\u{2192}'),
    ("larr", '\u{2190}'),
    ("check", '\u{2713}'),
    ("lsaquo", '\u{2039}'),
    ("rsaquo", '\u{203a}'),
    ("NewLine", '\n'),
    ("Tab", ' '),
    ("colon", ':'),
    ("sol", '/'),
    ("commat", '@'),
    ("num", '#'),
    ("excl", '!'),
    ("quest", '?'),
    ("period", '.'),
    ("comma", ','),
    ("lpar", '('),
    ("rpar", ')'),
    ("equals", '='),
    ("percnt", '%'),
    ("dollar", '$'),
    ("lowbar", '_'),
    ("dash", '\u{2010}'),
    ("ensp", ' '),
    ("emsp", ' '),
    ("thinsp", ' '),
    ("zwnj", '\u{200c}'),
    ("zwj", '\u{200d}'),
    ("Scaron", '\u{160}'),
    ("scaron", '\u{161}'),
    ("OElig", '\u{152}'),
    ("oelig", '\u{153}'),
];
