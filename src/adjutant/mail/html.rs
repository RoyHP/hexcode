//! The text of a mail that came as a web page.
//!
//! No page is made of it: tags are read one after the other, and all that is kept is
//! text, where lines end, what is quoted, and where a link leads that says something
//! else. Styles, scripts and what a page hides are dropped with all that is in them;
//! what is hidden from the reader is not to be read by a model behind their back.
//! Whatever the page is, the work is no more than a few passes over it, and what is
//! nested deeper than any real mail is left out.

/// How much of a page is read, how deep, and how much text is made of it, in bytes.
const PAGE_MOST: usize = 2 << 20;
const DEPTH_MOST: usize = 256;
const TEXT_MOST: usize = 400_000;
/// The longest a link is written out.
const LINK_MOST: usize = 300;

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

struct Open<'a> {
    name: &'a str,
    what: What,
    hidden: bool,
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
    hidden: usize,
    /// Where the link leads that is open, and where its text began.
    link: Option<(String, usize)>,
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
        hidden: 0,
        link: None,
    };
    made.read(page);
    made.end_link();
    made.out
}

impl<'a> Page<'a> {
    fn read(&mut self, page: &'a str) {
        let mut rest = page;
        while !rest.is_empty() && self.out.len() < TEXT_MOST {
            let Some(at) = rest.find('<') else {
                self.words(rest);
                return;
            };
            self.words(&rest[..at]);
            rest = &rest[at..];
            let after = &rest[1..];
            let begins = after.as_bytes().first().copied().unwrap_or(b' ');
            if let Some(comment) = after.strip_prefix("!--") {
                // (One that never ends takes the rest with it, as in a browser.)
                rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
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
                rest = tag.rest;
                let dropped = [
                    "script", "style", "title", "template", "noscript", "textarea", "svg", "math",
                    "object", "iframe", "select", "audio", "video", "canvas",
                ];
                match dropped.iter().find(|name| tag.is(name)) {
                    Some(name) if !tag.closed => rest = past(rest, name),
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
        match () {
            () if tag.is("br") => {
                self.breaks = (self.breaks + 1).min(2);
                return;
            }
            () if tag.is("hr") => return self.line(2),
            () if tag.is("img") => {
                let text = tag.value("alt").unwrap_or_default();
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
        let class = tag.value("class").unwrap_or_default();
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
            What::Link => self.ends_before(What::Link, BOXES),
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
        let hidden = tag.is_hidden();
        self.open.push(Open {
            name: tag.name,
            what,
            hidden,
        });
        self.hidden += usize::from(hidden);
        match what {
            What::Quote => self.quotes += 1,
            What::Verbatim => self.verbatim += 1,
            What::Item if self.hidden == 0 => self.words("- "),
            What::Link => {
                let to = tag.value("href").unwrap_or_default();
                self.link = Some((to, self.out.len()));
            }
            _ => {}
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
        if let Some(at) = self.open.iter().rposition(is_it) {
            self.shut(at);
        }
    }

    fn shut(&mut self, to: usize) {
        while self.open.len() > to {
            let Some(open) = self.open.pop() else {
                return;
            };
            match open.what {
                What::Quote => self.line(2),
                What::Verbatim => self.line(2),
                What::Paragraph => self.line(2),
                What::Item | What::Row | What::Box => self.line(1),
                What::Cell => self.space = true,
                What::Link => self.end_link(),
                What::Plain => {}
            }
            self.quotes -= usize::from(open.what == What::Quote);
            self.verbatim -= usize::from(open.what == What::Verbatim);
            self.hidden -= usize::from(open.hidden);
        }
    }

    fn line(&mut self, breaks: usize) {
        if self.hidden == 0 {
            self.breaks = self.breaks.max(breaks);
        }
    }

    fn words(&mut self, text: &str) {
        if self.hidden > 0 || self.beyond > 0 || text.is_empty() {
            return;
        }
        let text = entities(text);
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

/// What comes after the end of an element that is dropped whole.
fn past<'a>(rest: &'a str, name: &str) -> &'a str {
    let mut from = 0;
    while let Some(at) = rest[from..].find("</") {
        let at = from + at + 2;
        let is_it = (rest.as_bytes()[at..].get(..name.len()))
            .is_some_and(|its| its.eq_ignore_ascii_case(name.as_bytes()));
        if is_it {
            return rest[at..].find('>').map_or("", |end| &rest[at + end + 1..]);
        }
        from = at;
    }
    ""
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

    /// The value of an attribute, the first of that name.
    fn value(&self, wanted: &str) -> Option<String> {
        let mut rest = self.inside;
        // (No tag of a mail has as many.)
        for _ in 0..60 {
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
                return None;
            }
            if name.eq_ignore_ascii_case(wanted) {
                return Some(value.to_owned());
            }
        }
        None
    }

    /// Whether the page keeps what is in it from being seen.
    fn is_hidden(&self) -> bool {
        if self.value("hidden").is_some() {
            return true;
        }
        let Some(style) = self.value("style") else {
            return false;
        };
        let style = entities(&style).to_ascii_lowercase();
        // (`!important` changes nothing here.)
        let style = style.replace("!important", "");
        style
            .split(';')
            .filter_map(|one| one.split_once(':'))
            .any(|(name, value)| {
                let value: String = value.split_whitespace().collect();
                let number = || {
                    let digits =
                        value.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
                    digits.parse::<f32>().ok()
                };
                match name.trim() {
                    "display" => value == "none",
                    "visibility" => value == "hidden" || value == "collapse",
                    "mso-hide" => value == "all",
                    "opacity" => number().is_some_and(|n| n < 0.05),
                    // (Nobody reads letters of a point or two.)
                    "font-size" => number().is_some_and(|n| {
                        n < 0.2 || (n <= 2.0 && !value.ends_with("em") && !value.ends_with('%'))
                    }),
                    "max-height" | "max-width" => number() == Some(0.0),
                    "text-indent" => number().is_some_and(|n| n <= -500.0),
                    _ => false,
                }
            })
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
        let known = end.and_then(|end| Some((entity(&rest[..end])?, end)));
        match known {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    // The hundred of Latin-1 in their order, and those that mail has beside them.
    const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy \
        reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 \
        frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml \
        Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave \
        Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil \
        egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde \
        ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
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
    let other = OTHERS.iter().find(|(its, _)| *its == name).map(|(_, c)| *c);
    other.or_else(|| {
        let at = LATIN.split_ascii_whitespace().position(|its| its == name)?;
        char::from_u32(0xa0 + at as u32)
    })
}
