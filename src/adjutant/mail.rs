//! Reading a mail: from what Gmail hands out of one to what is shown and asked about.
//!
//! All of it was written by a stranger's program, and some of it to mislead. So
//! nothing here follows, fetches or runs anything, every step has a limit, and what
//! could hide something from the reader is taken out: what a page styles away, and
//! where a link leads when its text says something else.

use std::time::SystemTime;

use base64::{
    Engine as _,
    alphabet::{STANDARD, URL_SAFE},
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};
use serde_json::Value;

use super::{Attachment, plain, store::Person, when};

mod html;

/// How much is kept of one message, in characters.
const TEXT_MOST: usize = 40_000;
const QUOTED_MOST: usize = 20_000;
/// How much of one part is looked at, in bytes.
const PART_MOST: usize = 2 << 20;
/// And of all parts of one message.
const MESSAGE_MOST: usize = 4 << 20;
const LABELS_MOST: usize = 200;
const PARTS_MOST: usize = 200;
const DEPTH_MOST: usize = 24;
const PEOPLE_MOST: usize = 60;
const ATTACHED_MOST: usize = 40;
const HEADER_MOST: usize = 20_000;

/// One message, read.
#[derive(Clone, Debug, Default)]
pub struct Letter {
    pub id: String,
    pub from: Person,
    /// Whom it is addressed to, those who get a copy included.
    pub to: Vec<Person>,
    pub subject: String,
    pub at: Option<SystemTime>,
    pub text: String,
    pub quoted: String,
    pub attached: Vec<Attachment>,
    /// It came by a list, or says itself that a program sent it.
    pub by_list: bool,
    /// Gmail's own labels of it.
    pub labels: Vec<String>,
}

impl Letter {
    pub fn has(&self, label: &str) -> bool {
        self.labels.iter().any(|l| l == label)
    }

    /// One message as Gmail's API has it, but for what is written in it: of that there is
    /// only the beginning that Gmail shows (see [`Letter::fill`]).
    pub fn outline(message: &Value) -> Option<Self> {
        let payload = &message["payload"];
        let headers = Headers(payload["headers"].as_array().map_or(&[], Vec::as_slice));
        let mut from = people(headers.get("from").unwrap_or_default());
        let mut to = Vec::new();
        for name in ["to", "cc"] {
            to.extend(people(headers.get(name).unwrap_or_default()));
        }
        to.truncate(PEOPLE_MOST);
        let subject = words(headers.get("subject").unwrap_or_default());
        let snippet = message["snippet"].as_str().unwrap_or_default();
        let labels = message["labelIds"].as_array().into_iter().flatten();
        let sent_by = headers.get("auto-submitted").unwrap_or("no");
        let precedence = headers.get("precedence").unwrap_or_default();
        Some(Self {
            id: message["id"].as_str()?.to_owned(),
            from: match from.is_empty() {
                true => Person::default(),
                false => from.swap_remove(0),
            },
            to,
            subject: line(&subject, 300),
            at: millis(&message["internalDate"]).and_then(when::from_millis),
            text: plain(&html::text(first(snippet, 2_000)), TEXT_MOST),
            quoted: String::new(),
            attached: Vec::new(),
            by_list: headers.get("list-id").is_some()
                || headers.get("list-unsubscribe").is_some()
                || !sent_by.trim().eq_ignore_ascii_case("no")
                || ["bulk", "list", "junk"].contains(&precedence.trim()),
            labels: labels
                .take(LABELS_MOST)
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        })
    }

    /// Read what is written in it, and what is attached. `left` is how many bytes more may
    /// be read of all the mail that this is one of: without any the outline has to do.
    pub fn fill(&mut self, message: &Value, left: &mut usize) {
        let payload = &message["payload"];
        let mut found = Found {
            left: (*left).min(MESSAGE_MOST),
            ..Found::default()
        };
        let before = found.left;
        found.walk(payload, 0);
        *left -= before - found.left;
        // (Gmail has other numbers for what is attached each time it is asked; the
        // message and which part of it are always the same.)
        for attachment in &mut found.attached {
            attachment.id = format!("{}/{}", self.id, attachment.id);
        }
        self.attached = found.attached;
        // (Fetched without its parts, or with none that can be read, there is only the
        // beginning.)
        if found.text.trim().is_empty() && (payload["body"].is_null() || found.is_cut) {
            return;
        }
        let (text, quoted) = part(&found.text, is_forward(&self.subject));
        self.text = plain(&text, TEXT_MOST);
        self.quoted = plain(&quoted, QUOTED_MOST);
    }

    #[cfg(test)]
    fn read(message: &Value) -> Option<Self> {
        let mut letter = Self::outline(message)?;
        letter.fill(message, &mut { usize::MAX });
        Some(letter)
    }
}

/// A number that is written as one or as a text.
pub fn millis(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

/// Text for one line.
pub fn line(text: &str, most: usize) -> String {
    let plain = plain(text, most.saturating_mul(4));
    let mut out = String::new();
    for word in plain.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    cut(&out, most)
}

/// The beginning of a text, with a sign that it goes on.
pub fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        None => text.to_owned(),
        Some(_) => {
            let kept: String = text.chars().take(most.saturating_sub(1)).collect();
            format!("{}\u{2026}", kept.trim_end())
        }
    }
}

struct Headers<'a>(&'a [Value]);

impl<'a> Headers<'a> {
    fn get(&self, name: &str) -> Option<&'a str> {
        let is_it = |header: &&Value| {
            let its = header["name"].as_str().unwrap_or_default();
            its.eq_ignore_ascii_case(name)
        };
        let value = self.0.iter().take(500).find(is_it)?["value"].as_str()?;
        Some(first(value, HEADER_MOST))
    }
}

/// No more than so many bytes of a text, ending between two characters.
fn first(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}

/// What was found in the parts of a message.
#[derive(Default)]
struct Found {
    text: String,
    /// (By the number of its part alone.)
    attached: Vec<Attachment>,
    looked: usize,
    /// How many bytes more are read, and whether there would have been more.
    left: usize,
    is_cut: bool,
}

impl Found {
    fn walk(&mut self, part: &Value, depth: usize) {
        self.looked += 1;
        if depth > DEPTH_MOST || self.looked > PARTS_MOST {
            return;
        }
        let kind = part["mimeType"].as_str().unwrap_or_default();
        let kind = kind.to_ascii_lowercase();
        let name = part["filename"].as_str().unwrap_or_default();
        let is_text = ["text/plain", "text/html"].contains(&kind.as_str());
        if !name.is_empty() || (!is_text && !kind.starts_with("multipart/") && depth > 0) {
            // (A mail inside a mail as well: it is not the one that was written.)
            if self.attached.len() < ATTACHED_MOST {
                self.attached.push(Attachment {
                    id: line(part["partId"].as_str().unwrap_or_default(), 60),
                    name: match name.is_empty() {
                        true => line(&kind, 100),
                        false => shortened(&words(first(name, HEADER_MOST)), 200),
                    },
                    bytes: part["body"]["size"].as_u64().unwrap_or(0),
                });
            }
            return;
        }
        if is_text {
            let size = part["body"]["data"].as_str().map_or(0, str::len);
            // (base64, which is a third larger than what is in it.)
            let size = size.min(PART_MOST / 3 * 4);
            if size > self.left {
                self.is_cut = true;
                return;
            }
            self.left -= size;
            self.add(&text_of(part, &kind));
            return;
        }
        let parts = part["parts"].as_array().map_or(&[][..], Vec::as_slice);
        if kind != "multipart/alternative" {
            for part in parts.iter().take(PARTS_MOST) {
                self.walk(part, depth + 1);
            }
            return;
        }
        // The same thing in several forms: the plainest that has anything in it, and
        // what is attached to any of them.
        let mut best: Option<(bool, String)> = None;
        for part in parts.iter().take(PARTS_MOST) {
            let mut one = Self {
                looked: self.looked,
                left: self.left,
                ..Self::default()
            };
            one.walk(part, depth + 1);
            (self.looked, self.left) = (one.looked, one.left);
            self.is_cut |= one.is_cut;
            let room = ATTACHED_MOST.saturating_sub(self.attached.len());
            self.attached.extend(one.attached.into_iter().take(room));
            let is_plain = part["mimeType"].as_str() == Some("text/plain");
            let better = match &best {
                _ if one.text.trim().is_empty() => false,
                None => true,
                Some((was_plain, _)) => is_plain && !was_plain,
            };
            if better {
                best = Some((is_plain, one.text));
            }
        }
        if let Some((_, text)) = best {
            self.add(&text);
        }
    }

    fn add(&mut self, text: &str) {
        if self.text.len() < PART_MOST {
            if !self.text.is_empty() {
                self.text.push_str("\n\n");
            }
            self.text.push_str(first(text, PART_MOST));
        }
    }
}

fn text_of(part: &Value, kind: &str) -> String {
    let headers = Headers(part["headers"].as_array().map_or(&[], Vec::as_slice));
    let about = headers.get("content-type").unwrap_or_default();
    let bytes = unpacked(part["body"]["data"].as_str().unwrap_or_default());
    let text = decoded(&bytes, parameter(about, "charset").unwrap_or_default());
    match kind {
        "text/html" => html::text(&text),
        _ if parameter(about, "format").is_some_and(|f| f.eq_ignore_ascii_case("flowed")) => {
            let joined = parameter(about, "delsp").is_some_and(|d| d.eq_ignore_ascii_case("yes"));
            unflowed(&text, joined)
        }
        _ => text,
    }
}

/// `utf-8` of `text/plain; charset="utf-8"`.
fn parameter<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').skip(1).find_map(|one| {
        let (its, value) = one.split_once('=')?;
        let value = value.trim().trim_matches('"');
        its.trim().eq_ignore_ascii_case(name).then_some(value)
    })
}

/// base64 as Gmail has it, or as mail has it; as much of it as makes sense.
fn unpacked(data: &str) -> Vec<u8> {
    const LENIENT: GeneralPurposeConfig = GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true);
    // (A limit that is whole groups of four.)
    let data = first(data, PART_MOST / 3 * 4);
    let alphabet = match data.contains(['+', '/']) {
        true => &STANDARD,
        false => &URL_SAFE,
    };
    let engine = GeneralPurpose::new(alphabet, LENIENT);
    if let Ok(bytes) = engine.decode(data) {
        return bytes;
    }
    let is_in = |b: &u8| b.is_ascii_alphanumeric() || b"+/-_".contains(b);
    let mut kept: Vec<u8> = data.bytes().filter(is_in).collect();
    if kept.len() % 4 == 1 {
        kept.pop();
    }
    engine.decode(kept).unwrap_or_default()
}

/// The same for a file, which is whole or nothing.
pub fn unpacked_whole(data: &str) -> Option<Vec<u8>> {
    const EITHER: GeneralPurposeConfig =
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    GeneralPurpose::new(&URL_SAFE, EITHER).decode(data).ok()
}

/// A file's name in no more than so many characters, with what kind it is.
fn shortened(name: &str, most: usize) -> String {
    let name = line(name, HEADER_MOST);
    match name.rsplit_once('.') {
        Some((stem, kind)) if kind.chars().count() <= 12 && name.chars().count() > most => {
            format!("{}.{kind}", cut(stem, most - 13))
        }
        _ => cut(&name, most),
    }
}

/// A name for a file, made of the one a stranger gave it: it leads nowhere, hides
/// nothing and is no option, and what kind of file it says it is stays.
pub fn harmless(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let safe = |c: char| match c.is_alphanumeric() || " ._-()+,".contains(c) {
        true => c,
        false => '_',
    };
    let safe: String = line(last, HEADER_MOST).chars().map(safe).collect();
    let safe = safe.trim_matches([' ', '.', '-']);
    let (stem, kind) = match safe.rsplit_once('.') {
        Some((stem, kind)) if !stem.is_empty() && kind.len() <= 12 => (stem, format!(".{kind}")),
        _ => (safe, String::new()),
    };
    // (A name may be 255 bytes long, and the app puts something to it on the way to
    // another machine.)
    let stem = first(stem, 120).trim_end();
    match stem.is_empty() {
        true => format!("attachment{kind}"),
        false => format!("{stem}{kind}"),
    }
}

/// Bytes as the text they are in a charset. What is good UTF-8 is that, whatever it
/// says it is: in any other it would hardly be by chance, and Gmail has often turned a
/// part into UTF-8 already and left its name as it was.
fn decoded(bytes: &[u8], charset: &str) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.trim_start_matches('\u{feff}').to_owned();
    }
    let charset = charset.trim().to_ascii_lowercase();
    match charset.as_str() {
        "utf-16" | "utf-16le" | "utf-16be" => {
            let big = charset.ends_with("be") || bytes.starts_with(&[0xfe, 0xff]);
            let units = bytes.as_chunks::<2>().0.iter().map(|two| match big {
                true => u16::from_be_bytes(*two),
                false => u16::from_le_bytes(*two),
            });
            let text = char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}'));
            text.collect::<String>()
                .trim_start_matches('\u{feff}')
                .to_owned()
        }
        "utf-8" | "utf8" => String::from_utf8_lossy(bytes).into_owned(),
        _ => {
            let table: &[char; 256] = match charset.as_str() {
                "windows-1250" | "cp1250" => &charsets::WINDOWS_1250,
                "windows-1251" | "cp1251" => &charsets::WINDOWS_1251,
                "iso-8859-2" | "latin2" => &charsets::LATIN_2,
                "iso-8859-15" | "latin9" | "latin-9" => &charsets::LATIN_9,
                // What is called Latin-1, or nothing at all, is as a rule this.
                _ => &charsets::WINDOWS_1252,
            };
            bytes.iter().map(|b| table[*b as usize]).collect()
        }
    }
}

mod charsets {
    /// The first half is ASCII in all of them.
    const fn table(from: usize, upper: &str) -> [char; 256] {
        let mut out = ['\u{fffd}'; 256];
        let mut at = 0;
        while at < from {
            out[at] = at as u8 as char;
            at += 1;
        }
        let bytes = upper.as_bytes();
        let mut read = 0;
        while read < bytes.len() {
            // (No character here takes more than three bytes.)
            let (code, size) = match bytes[read] {
                b if b < 0x80 => (b as u32, 1),
                b if b < 0xe0 => ((b as u32 & 0x1f) << 6 | bytes[read + 1] as u32 & 0x3f, 2),
                b => (
                    (b as u32 & 0xf) << 12
                        | (bytes[read + 1] as u32 & 0x3f) << 6
                        | bytes[read + 2] as u32 & 0x3f,
                    3,
                ),
            };
            if let Some(c) = char::from_u32(code) {
                out[at] = c;
            }
            read += size;
            at += 1;
        }
        assert!(at == 256);
        out
    }

    // (A \u{fffd} is a place with nothing in it.)
    pub const WINDOWS_1252: [char; 256] = table(
        0x80,
        "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}Ž\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}žŸ\
         \u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞß\
         àáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ",
    );
    pub const LATIN_9: [char; 256] = table(
        0xa0,
        "\u{a0}¡¢£€¥Š§š©ª«¬\u{ad}®¯°±²³Žµ¶·ž¹º»ŒœŸ¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞß\
         àáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ",
    );
    pub const LATIN_2: [char; 256] = table(
        0xa0,
        "\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢß\
         ŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙",
    );
    pub const WINDOWS_1250: [char; 256] = table(
        0x80,
        "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\
         \u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢß\
         ŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙",
    );
    pub const WINDOWS_1251: [char; 256] = table(
        0x80,
        "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{fffd}™љ›њќћџ\
         \u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ\
         абвгдежзийклмнопрстуфхцчшщъыьэюя",
    );
}

/// A header's text, with what is packed in it (`=?utf-8?Q?Caf=C3=A9?=`) unpacked.
fn words(header: &str) -> String {
    let mut out = String::new();
    // Bytes of words that follow each other in one charset: a character may be
    // parted between two of them.
    let mut held: (String, Vec<u8>) = Default::default();
    let mut rest = header;
    let mut after_word = false;
    while let Some(at) = rest.find("=?") {
        let (before, from) = rest.split_at(at);
        let Some((charset, bytes, after)) = packed(from) else {
            flush(&mut held, &mut out);
            out.push_str(before);
            out.push_str("=?");
            rest = &from[2..];
            after_word = false;
            continue;
        };
        // (The space between two such words is not part of the text.)
        if !(after_word && before.trim().is_empty()) {
            flush(&mut held, &mut out);
            out.push_str(before);
        }
        if !held.0.eq_ignore_ascii_case(charset) {
            flush(&mut held, &mut out);
            held.0 = charset.to_owned();
        }
        held.1.extend(bytes);
        rest = after;
        after_word = true;
    }
    flush(&mut held, &mut out);
    out.push_str(rest);
    out
}

fn flush(held: &mut (String, Vec<u8>), out: &mut String) {
    out.push_str(&decoded(&held.1, &held.0));
    held.1.clear();
}

/// One such word at the start of a text: its charset, its bytes, and what follows.
fn packed(text: &str) -> Option<(&str, Vec<u8>, &str)> {
    let mut parts = text.strip_prefix("=?")?.splitn(3, '?');
    let (charset, way, rest) = (parts.next()?, parts.next()?, parts.next()?);
    // (A charset may have a language after it.)
    let charset = charset.split('*').next().unwrap_or_default();
    if charset.is_empty() || charset.len() > 40 {
        return None;
    }
    let end = rest.find("?=")?;
    let (inside, after) = (&rest[..end], &rest[end + 2..]);
    if inside.len() > 2_000 || inside.contains(char::is_whitespace) {
        return None;
    }
    let bytes = match way {
        "B" | "b" => unpacked(inside),
        "Q" | "q" => {
            let mut bytes = Vec::with_capacity(inside.len());
            let mut inside = inside.bytes();
            while let Some(b) = inside.next() {
                bytes.push(match b {
                    b'_' => b' ',
                    b'=' => {
                        let mut digit = || (inside.next()? as char).to_digit(16);
                        let (high, low) = (digit()?, digit()?);
                        (high * 16 + low) as u8
                    }
                    b => b,
                });
            }
            bytes
        }
        _ => return None,
    };
    Some((charset, bytes, after))
}

/// The people a header names: `"Ortega, Sam" <sam@example.com>, dana@example.com`.
fn people(header: &str) -> Vec<Person> {
    let mut found = Vec::new();
    let (mut name, mut address) = (String::new(), None::<String>);
    let (mut quoted, mut escaped, mut comment) = (false, false, 0usize);
    let mut aside = String::new();
    let mut end = |name: &mut String, address: &mut Option<String>, aside: &mut String| {
        let words = |text: &str| line(&words(text), 120);
        let bare = name.trim().to_owned();
        let person = match address.take() {
            Some(address) => Some((words(&bare), address)),
            // No brackets: it is the address itself, with a name in a comment if any.
            None if bare.contains('@') => Some((words(aside), bare)),
            None => None,
        };
        name.clear();
        aside.clear();
        if let Some((name, address)) = person
            && found.len() < PEOPLE_MOST
        {
            let address = line(&address, 254);
            // A name that is only the address again is none.
            let name = match name.eq_ignore_ascii_case(&address) {
                true => String::new(),
                false => name.trim_matches(['"', '\'']).to_owned(),
            };
            found.push(Person { name, address });
        }
    };
    for c in header.chars() {
        match c {
            _ if escaped => {
                name.push(c);
                escaped = false;
            }
            '\\' if quoted => escaped = true,
            '"' if comment == 0 && address.is_none() => quoted = !quoted,
            _ if quoted => name.push(c),
            '(' => comment += 1,
            ')' if comment > 0 => comment -= 1,
            _ if comment > 0 => aside.push(c),
            '<' => address = Some(String::new()),
            '>' => {}
            ',' | ';' => end(&mut name, &mut address, &mut aside),
            // (The name of a group.)
            ':' if address.is_none() && !name.contains('@') => name.clear(),
            c => match &mut address {
                Some(address) if !c.is_whitespace() => address.push(c),
                Some(_) => {}
                None => name.push(c),
            },
        }
    }
    end(&mut name, &mut address, &mut aside);
    found
}

/// Lines that a program broke, whole again (RFC 3676): one that ends in a space goes on
/// in the next.
fn unflowed(text: &str, joined: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let depth = |line: &str| line.bytes().take_while(|b| *b == b'>').count();
    let mut before: Option<usize> = None;
    for line in text.lines() {
        let deep = depth(line);
        let inside = &line[deep..];
        let inside = inside.strip_prefix(' ').unwrap_or(inside);
        if before != Some(deep) {
            if before.is_some() {
                out.push('\n');
            }
            out.extend(std::iter::repeat_n('>', deep));
            if deep > 0 {
                out.push(' ');
            }
        }
        // (The line before a signature ends in a space and goes no further.)
        let soft = inside.ends_with(' ') && inside != "-- ";
        out.push_str(match soft && joined {
            true => &inside[..inside.len() - 1],
            false => inside,
        });
        before = soft.then_some(deep);
        if !soft {
            out.push('\n');
        }
    }
    out
}

fn is_forward(subject: &str) -> bool {
    let start: String = subject.trim_start().chars().take(5).collect();
    let start = start.to_lowercase();
    ["fw:", "fwd:", "wg:", "tr:", "rv:", "i:"]
        .iter()
        .any(|f| start.starts_with(f))
}

/// A subject as it was before anybody answered.
pub fn bare_subject(subject: &str) -> &str {
    let mut rest = subject.trim();
    while let Some((start, after)) = rest.split_once(':') {
        let start = start.trim().to_lowercase();
        // (`Re[2]:` as well.)
        let start = start.split('[').next().unwrap_or_default();
        if !["re", "aw", "fw", "fwd", "wg", "sv", "antw", "tr", "rv"].contains(&start) {
            break;
        }
        rest = after.trim_start();
    }
    rest
}

/// What was written, and apart from it what is quoted of earlier mails and the
/// signature. What is quoted between the lines of an answer stays where it is, and so
/// does what is forwarded: that is what was sent.
fn part(text: &str, forwarded: bool) -> (String, String) {
    let text = text.replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let is_quote = |line: &str| line.trim_start().starts_with('>');
    let is_blank = |line: &str| line.trim().is_empty();
    let mut end = lines.len();
    if !forwarded && let Some(at) = below(&lines) {
        end = at;
    }
    // From the end up: quoted lines, with the line that says whose they are.
    let written = |lines: &[&str]| {
        lines
            .iter()
            .rposition(|line| !is_blank(line))
            .map(|at| at + 1)
    };
    let last = written(&lines[..end]).unwrap_or(0);
    if last > 0 && is_quote(lines[last - 1]) {
        let mut from = last;
        while from > 0 && (is_quote(lines[from - 1]) || is_blank(lines[from - 1])) {
            from -= 1;
        }
        end = from - attribution(&lines[..from]);
    }
    if let Some(at) = lines[..end].iter().position(|line| is_signature(line)) {
        end = at;
    }
    let mut start = 0;
    // An answer below what it answers.
    let first = lines[..end]
        .iter()
        .position(|line| !is_blank(line))
        .unwrap_or(end);
    let head = (0..4).find(|n| {
        lines[..end]
            .get(first + n)
            .is_some_and(|line| is_quote(line))
    });
    if let Some(head) = head
        && attribution(&lines[first..first + head]) == head
    {
        let quote = first + head;
        let after = lines[quote..end]
            .iter()
            .position(|l| !is_quote(l) && !is_blank(l));
        let after = after.map(|after| quote + after);
        // (With more quotes further down it answers them one by one.)
        if let Some(after) = after.filter(|after| !lines[*after..end].iter().any(|l| is_quote(l))) {
            start = after;
        }
    }
    let joined = |lines: &[&str]| tidy(&lines.join("\n"));
    let quoted = match (joined(&lines[..start]), joined(&lines[end..])) {
        (above, below) if above.is_empty() || below.is_empty() => above + &below,
        (above, below) => format!("{above}\n\n{below}"),
    };
    let text = joined(&lines[start..end]);
    // (Nothing but a quote is what was sent, then.)
    match text.is_empty() {
        true => (quoted, String::new()),
        false => (text, quoted),
    }
}

/// Where an earlier mail begins that is not marked line by line: under a rule, or with
/// the lines of its head.
fn below(lines: &[&str]) -> Option<usize> {
    let is_rule = |line: &str| {
        let bare = line.trim().trim_matches(['-', '_', ' ']).to_lowercase();
        line.trim().starts_with("--")
            && [
                "original message",
                "reply message",
                "ursprüngliche nachricht",
                "message d'origine",
            ]
            .contains(&bare.as_str())
    };
    let field = |line: &str| {
        let (name, value) = line.trim().trim_start_matches('*').split_once(':')?;
        let name = name.trim_matches(['*', ' ']).to_lowercase();
        let known = [
            "from", "sent", "date", "to", "cc", "subject", "von", "gesendet", "datum", "an",
            "betreff", "de", "envoyé", "à", "objet", "enviado", "para", "asunto",
        ];
        (known.contains(&name.as_str()) && !value.trim().is_empty()).then_some(name)
    };
    let first = |name: &str| ["from", "von", "de"].contains(&name);
    (0..lines.len()).find(|at| {
        if is_rule(lines[*at]) {
            return true;
        }
        if !field(lines[*at]).is_some_and(|name| first(&name)) {
            return false;
        }
        let next = lines[at + 1..]
            .iter()
            .take(8)
            .filter(|line| !line.trim().is_empty());
        next.take(3).filter(|line| field(line).is_some()).count() >= 2
    })
}

/// How many of the last lines say whose the quote is that follows: `On Tuesday Dana
/// Whitfield wrote:`, often broken over two or three.
fn attribution(lines: &[&str]) -> usize {
    let end = lines.iter().rposition(|line| !line.trim().is_empty());
    let Some(end) = end else {
        return lines.len();
    };
    if !lines[end].trim_end().ends_with(':') {
        return 0;
    }
    let from = (0..3).filter_map(|up| end.checked_sub(up)).find(|at| {
        let line = lines[*at].trim_start();
        let starts = [
            "On ", "Am ", "Le ", "El ", "Il ", "Op ", "Den ", "Em ", "W dniu ",
        ];
        starts.iter().any(|start| line.starts_with(start))
    });
    let whole = from.map(|from| lines[from..=end].join(" "));
    // (It has a time or an address in it; "On the other hand:" has not.)
    let is_one = |whole: &str| whole.contains('@') || whole.contains(|c: char| c.is_ascii_digit());
    match (from, whole) {
        (Some(from), Some(whole)) if is_one(&whole) => lines.len() - from,
        _ => 0,
    }
}

fn is_signature(line: &str) -> bool {
    let line = line.trim();
    let short = line.chars().count() < 60;
    let by_phone = [
        "Sent from my ",
        "Von meinem ",
        "Get Outlook for ",
        "Envoyé de mon ",
    ];
    line == "--" || (short && by_phone.iter().any(|start| line.starts_with(start)))
}

/// Without empty lines at either end, and never two of them together.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut empty = 0;
    for line in text.split('\n') {
        match line.trim().is_empty() {
            true => empty += 1,
            false => {
                if !out.is_empty() {
                    out.push_str(if empty > 0 { "\n\n" } else { "\n" });
                }
                out.push_str(line.trim_end());
                empty = 0;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
