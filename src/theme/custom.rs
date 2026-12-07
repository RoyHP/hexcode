//! Themes of the user's own: one of the others taken as a start, any of
//! its colours changed, and kept under a name in the settings file. From
//! then on it is a theme like the rest, at the top of the list.
//!
//! All its colours are kept, not only those changed: a theme of one's own
//! looks the same whatever later becomes of the one it started from.
//! What it started from is kept beside them only to be shown. Unlike the
//! built-in ones it may be light: what is said to programs that ask
//! follows its background.
//!
//! In the file each is `{ "name", "based_on", "colors": { "background":
//! "#rrggbb", "foreground", "cursor", "cursor_text",
//! "selection_background", "selection_foreground", "palette": [sixteen]
//! } }`, the four in the middle only where the theme has them. One that
//! cannot be read is passed over, and left in the file as it is.

use std::borrow::Cow;

use serde_json::{Map, Value, json};

use super::{Rgb, Theme, all};

/// The longest a name may be, in characters.
pub const NAME_CHARS: usize = 60;

/// How many colours a theme has to change: the background, the text, the
/// cursor and what is under it, a selection and its text, and the
/// sixteen.
pub const COLOURS: usize = 22;

/// Each of them, as the editor calls it.
pub const LABELS: [&str; COLOURS] = [
    "Background",
    "Text",
    "Cursor",
    "Text under cursor",
    "Selection background",
    "Selection text",
    "Black",
    "Red",
    "Green",
    "Yellow",
    "Blue",
    "Magenta",
    "Cyan",
    "White",
    "Bright black",
    "Bright red",
    "Bright green",
    "Bright yellow",
    "Bright blue",
    "Bright magenta",
    "Bright cyan",
    "Bright white",
];

/// Where the sixteen start among them.
pub const PALETTE_AT: usize = 6;

/// What the file calls those before the sixteen (which are a list there,
/// under "palette").
const KEYS: [&str; PALETTE_AT] = [
    "background",
    "foreground",
    "cursor",
    "cursor_text",
    "selection_background",
    "selection_foreground",
];

/// A colour's label as one word, in small letters (`bright-red`), as a
/// test names it and the diagnostics show it.
pub fn slug(row: usize) -> String {
    LABELS[row].to_lowercase().replace(' ', "-")
}

/// The colour a test names: by its label as one word, or as the file
/// calls it.
pub fn row_named(name: &str) -> Option<usize> {
    (0..COLOURS).find(|row| {
        slug(*row).eq_ignore_ascii_case(name)
            || KEYS
                .get(*row)
                .is_some_and(|key| key.eq_ignore_ascii_case(name))
    })
}

/// Whether a theme may go without that colour, and have what it does
/// without one ("auto"): the cursor's and a selection's.
pub fn optional(row: usize) -> bool {
    (2..PALETTE_AT).contains(&row)
}

/// A theme of the user's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Custom {
    /// The theme it was started from, by name: only to be shown.
    pub based_on: String,
    pub theme: Theme,
}

/// A theme's colours in the order the editor shows them.
pub fn colours(theme: &Theme) -> [Option<Rgb>; COLOURS] {
    let mut all = [None; COLOURS];
    all[0] = Some(theme.background);
    all[1] = Some(theme.foreground);
    all[2] = theme.cursor;
    all[3] = theme.cursor_text;
    all[4] = theme.selection;
    all[5] = theme.selection_text;
    for (to, from) in all[PALETTE_AT..].iter_mut().zip(theme.palette) {
        *to = Some(from);
    }
    all
}

/// A theme of those colours, if it has every one it must.
pub fn theme_of(name: &str, colours: &[Option<Rgb>; COLOURS]) -> Option<Theme> {
    let mut palette = [[0; 3]; 16];
    for (to, from) in palette.iter_mut().zip(&colours[PALETTE_AT..]) {
        *to = (*from)?;
    }
    Some(Theme {
        name: Cow::Owned(name.to_owned()),
        background: colours[0]?,
        foreground: colours[1]?,
        palette,
        // All sixteen are given: even one started from HexCode's own
        // keeps the colours it had then.
        own_palette: true,
        cursor: colours[2],
        cursor_text: colours[3],
        selection: colours[4],
        selection_text: colours[5],
    })
}

/// A colour as it is written: `#rrggbb`.
pub fn hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// A colour as typed: three or six hex digits, with a `#` or without.
pub fn parse_hex(text: &str) -> Option<Rgb> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |at: usize| u8::from_str_radix(&digits[at..=at], 16).ok();
    match digits.len() {
        // Each digit twice: #f80 is #ff8800.
        3 => Some([digit(0)? * 17, digit(1)? * 17, digit(2)? * 17]),
        6 => {
            let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
            Some([byte(0)?, byte(2)?, byte(4)?])
        }
        _ => None,
    }
}

/// A small step of a colour's hue, saturation or lightness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nudge {
    /// Round the colour wheel, in degrees.
    Hue(f64),
    /// Up or down, as a part of the whole (0.02 is two per cent).
    Saturation(f64),
    Lightness(f64),
}

/// A colour as hue (degrees), saturation and lightness (0 to 1). Kept
/// between nudges of a colour, so that one grey for a moment, or with too
/// little colour for a small step to show, still has the hue it had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsl {
    pub h: f64,
    pub s: f64,
    pub l: f64,
}

impl Hsl {
    pub fn of(rgb: Rgb) -> Self {
        let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let l = (most + least) / 2.0;
        let span = most - least;
        if span == 0.0 {
            return Self { h: 0.0, s: 0.0, l };
        }
        let s = span / (1.0 - (2.0 * l - 1.0).abs());
        let h = if most == r {
            ((g - b) / span).rem_euclid(6.0)
        } else if most == g {
            (b - r) / span + 2.0
        } else {
            (r - g) / span + 4.0
        } * 60.0;
        Self { h, s, l }
    }

    pub fn rgb(self) -> Rgb {
        let chroma = (1.0 - (2.0 * self.l - 1.0).abs()) * self.s;
        let h = self.h.rem_euclid(360.0) / 60.0;
        let x = chroma * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        let m = self.l - chroma / 2.0;
        [r, g, b].map(|c| ((c + m).clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    /// One step: the hue goes round, saturation and lightness stop at
    /// their ends.
    pub fn nudged(self, nudge: Nudge) -> Self {
        match nudge {
            Nudge::Hue(by) => Self {
                h: (self.h + by).rem_euclid(360.0),
                ..self
            },
            Nudge::Saturation(by) => Self {
                s: (self.s + by).clamp(0.0, 1.0),
                ..self
            },
            Nudge::Lightness(by) => Self {
                l: (self.l + by).clamp(0.0, 1.0),
                ..self
            },
        }
    }
}

/// Whether a theme other than the user's own goes by that name, in any
/// capitals.
fn built_in(name: &str) -> Option<&'static Theme> {
    all()
        .iter()
        .find(|theme| theme.name.eq_ignore_ascii_case(name))
}

/// What is wrong with a name a theme is about to be saved under, if
/// anything. `was` is the name it had, when it is one being changed.
pub fn name_problem(name: &str, own: &[Custom], was: Option<&str>) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Give the theme a name".to_owned());
    }
    if name.chars().count() > NAME_CHARS {
        return Some(format!("Keep the name to {NAME_CHARS} characters"));
    }
    if name.chars().any(char::is_control) {
        return Some("A name cannot hold control characters".to_owned());
    }
    // (One that has had a built-in one's name since before, written by
    // hand or since given to a built-in one, keeps it.)
    let keeps = was.is_some_and(|was| was.eq_ignore_ascii_case(name));
    if let Some(theme) = built_in(name).filter(|_| !keeps) {
        return Some(format!(
            "There is a built-in theme called {}: give yours a name of its own",
            theme.name
        ));
    }
    let taken = own.iter().any(|custom| {
        custom.theme.name.eq_ignore_ascii_case(name)
            && was.is_none_or(|was| !custom.theme.name.eq_ignore_ascii_case(was))
    });
    taken.then(|| format!("You already have a theme called {name}"))
}

/// A name no theme has yet, built-in or the user's own: `wanted`, or that
/// with " 2", " 3" and so on after it (cut short to leave room).
pub fn unique_name(wanted: &str, own: &[Custom]) -> String {
    let free = |name: &str| {
        built_in(name).is_none()
            && !own
                .iter()
                .any(|custom| custom.theme.name.eq_ignore_ascii_case(name))
    };
    let fit = |name: &str, room: usize| -> String {
        name.chars()
            .take(room)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    let wanted = fit(wanted.trim(), NAME_CHARS);
    if free(&wanted) {
        return wanted;
    }
    (2..)
        .map(|n| {
            let after = format!(" {n}");
            format!("{}{after}", fit(&wanted, NAME_CHARS - after.len()))
        })
        .find(|name| free(name))
        .unwrap_or(wanted)
}

impl Custom {
    /// An entry of the file's list, if it is one that can be read: a name
    /// that keeps to the rules, and every colour a theme must have, each
    /// a colour.
    pub fn from_json(entry: &Value) -> Option<Self> {
        let name = entry.get("name")?.as_str()?.trim();
        if name.is_empty()
            || name.chars().count() > NAME_CHARS
            || name.chars().any(char::is_control)
        {
            return None;
        }
        // (Only shown: one line, of a name's length at most, and none if
        // it is not words.)
        let based_on = entry
            .get("based_on")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(NAME_CHARS)
            .collect();
        let given = entry.get("colors")?.as_object()?;
        let colour = |value: &Value| value.as_str().and_then(parse_hex);
        let mut all = [None; COLOURS];
        for (row, key) in KEYS.iter().enumerate() {
            all[row] = match given.get(*key) {
                None | Some(Value::Null) if optional(row) => None,
                Some(value) => Some(colour(value)?),
                None => return None,
            };
        }
        let palette = given.get("palette")?.as_array()?;
        if palette.len() != 16 {
            return None;
        }
        for (to, from) in all[PALETTE_AT..].iter_mut().zip(palette) {
            *to = Some(colour(from)?);
        }
        Some(Self {
            based_on,
            theme: theme_of(name, &all)?,
        })
    }

    pub fn to_json(&self) -> Value {
        let all = colours(&self.theme);
        let mut given = Map::new();
        for (row, key) in KEYS.iter().enumerate() {
            if let Some(rgb) = all[row] {
                given.insert((*key).to_owned(), json!(hex(rgb)));
            }
        }
        given.insert(
            "palette".to_owned(),
            all[PALETTE_AT..]
                .iter()
                .flatten()
                .map(|c| json!(hex(*c)))
                .collect(),
        );
        json!({
            "name": self.theme.name,
            "based_on": self.based_on,
            "colors": given,
        })
    }

    /// Write it over the entry it was read from, keeping whatever else
    /// the entry holds, in it and among its colours (a colour now left to
    /// the theme is taken out).
    pub fn write_over(&self, entry: &mut Value) {
        let Value::Object(now) = self.to_json() else {
            return;
        };
        let Some(old) = entry.as_object_mut() else {
            *entry = Value::Object(now);
            return;
        };
        let mut colours = match old.remove("colors") {
            Some(Value::Object(colours)) => colours,
            _ => Map::new(),
        };
        for key in KEYS {
            colours.remove(key);
        }
        for (key, value) in now {
            match (key.as_str(), value) {
                ("colors", Value::Object(given)) => colours.extend(given),
                (_, value) => {
                    old.insert(key, value);
                }
            }
        }
        old.insert("colors".to_owned(), Value::Object(colours));
    }
}

/// The user's own themes in the file, those that can be read, each name
/// once (in any capitals: the first so called).
pub fn read_all(list: &[Value]) -> Vec<Custom> {
    let mut own: Vec<Custom> = Vec::new();
    for custom in list.iter().filter_map(Custom::from_json) {
        if !own
            .iter()
            .any(|had| had.theme.name.eq_ignore_ascii_case(&custom.theme.name))
        {
            own.push(custom);
        }
    }
    own
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::find;

    fn nord_of_my_own(name: &str) -> Custom {
        let mut theme = find("Nord").unwrap().clone();
        theme.name = Cow::Owned(name.to_owned());
        theme.own_palette = true;
        Custom {
            based_on: "Nord".to_owned(),
            theme,
        }
    }

    #[test]
    fn a_theme_of_ones_own_goes_into_the_file_and_comes_back_the_same() {
        let mine = nord_of_my_own("Harbour at night");
        let written = mine.to_json();
        assert_eq!(written["name"], "Harbour at night");
        assert_eq!(written["based_on"], "Nord");
        assert_eq!(written["colors"]["background"], "#2e3440");
        assert_eq!(written["colors"]["palette"].as_array().unwrap().len(), 16);
        assert_eq!(Custom::from_json(&written), Some(mine.clone()));
        // Without a cursor or a selection of its own, it says none.
        let mut plain = mine.clone();
        plain.theme.cursor = None;
        plain.theme.selection_text = None;
        let written = plain.to_json();
        assert!(written["colors"].get("cursor").is_none());
        assert!(written["colors"].get("selection_foreground").is_none());
        assert_eq!(Custom::from_json(&written), Some(plain));
    }

    #[test]
    fn an_entry_that_cannot_be_read_is_passed_over() {
        let good = nord_of_my_own("Harbour").to_json();
        let spoilt = |change: &dyn Fn(&mut Value)| {
            let mut entry = good.clone();
            change(&mut entry);
            Custom::from_json(&entry)
        };
        assert!(spoilt(&|_| {}).is_some());
        assert!(spoilt(&|e| e["name"] = json!("")).is_none());
        assert!(spoilt(&|e| e["name"] = json!("a\tb")).is_none());
        assert!(spoilt(&|e| e["name"] = json!("x".repeat(61))).is_none());
        assert!(spoilt(&|e| e["name"] = json!(7)).is_none());
        assert!(spoilt(&|e| e["colors"]["background"] = json!("#12345")).is_none());
        assert!(spoilt(&|e| e["colors"]["cursor"] = json!("blue")).is_none());
        assert!(spoilt(&|e| e["colors"]["palette"][3] = json!("#zzzzzz")).is_none());
        assert!(
            spoilt(&|e| {
                e["colors"]["palette"].as_array_mut().unwrap().pop();
            })
            .is_none()
        );
        assert!(
            spoilt(&|e| {
                e["colors"].as_object_mut().unwrap().remove("foreground");
            })
            .is_none()
        );
        assert!(spoilt(&|e| e["colors"] = json!([])).is_none());
        // What it was based on is only shown: without it, it is read.
        let read = spoilt(&|e| {
            e.as_object_mut().unwrap().remove("based_on");
        });
        assert_eq!(read.unwrap().based_on, "");
        // Shown on one line, it is kept to one, and short.
        let read = spoilt(&|e| e["based_on"] = json!(format!("a\nb{}", "c".repeat(99))));
        let based_on = read.unwrap().based_on;
        assert!(based_on.starts_with("abc") && based_on.chars().count() == NAME_CHARS);
        // A name with room round it is read without it.
        let read = spoilt(&|e| e["name"] = json!("  Harbour  ")).unwrap();
        assert_eq!(read.theme.name, "Harbour");
        // Of two by the same name in other capitals, the first is had.
        let list = vec![
            good.clone(),
            json!("nothing of the kind"),
            nord_of_my_own("HARBOUR").to_json(),
            nord_of_my_own("Quay").to_json(),
        ];
        let names: Vec<String> = read_all(&list)
            .into_iter()
            .map(|c| c.theme.name.into_owned())
            .collect();
        assert_eq!(names, ["Harbour", "Quay"]);
    }

    #[test]
    fn a_colour_is_typed_with_three_digits_or_six_and_a_hash_or_none() {
        assert_eq!(parse_hex("#ff8800"), Some([0xff, 0x88, 0x00]));
        assert_eq!(parse_hex("FF8800"), Some([0xff, 0x88, 0x00]));
        assert_eq!(parse_hex("#f80"), Some([0xff, 0x88, 0x00]));
        assert_eq!(parse_hex("abc"), Some([0xaa, 0xbb, 0xcc]));
        assert_eq!(parse_hex(" #102030 "), Some([0x10, 0x20, 0x30]));
        for bad in [
            "", "#", "#ff88", "#ff880", "#ff88000", "#gg8800", "##f80", "+f80", "é12",
        ] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
        assert_eq!(hex([0x0a, 0xbc, 0xff]), "#0abcff");
        assert_eq!(parse_hex(&hex([1, 2, 3])), Some([1, 2, 3]));
    }

    #[test]
    fn the_hue_goes_round_and_saturation_and_lightness_stop_at_their_ends() {
        let red = Hsl::of([0xff, 0, 0]);
        assert_eq!((red.h, red.s, red.l), (0.0, 1.0, 0.5));
        assert_eq!(red.rgb(), [0xff, 0, 0]);
        // Back from below nought to the top of the wheel.
        let back = red.nudged(Nudge::Hue(-3.0));
        assert!((back.h - 357.0).abs() < 1e-9);
        assert_eq!(back.nudged(Nudge::Hue(3.0)).rgb(), [0xff, 0, 0]);
        // A third of the way round red is green.
        let mut green = red;
        for _ in 0..40 {
            green = green.nudged(Nudge::Hue(3.0));
        }
        assert_eq!(green.rgb(), [0, 0xff, 0]);
        let mut grey = red;
        for _ in 0..100 {
            grey = grey.nudged(Nudge::Saturation(-0.02));
        }
        assert_eq!(grey.s, 0.0);
        assert_eq!(grey.rgb(), [0x80, 0x80, 0x80]);
        // Kept, a grey still has its hue: colour comes back as it was.
        let mut back = grey;
        for _ in 0..100 {
            back = back.nudged(Nudge::Saturation(0.02));
        }
        assert_eq!(back.rgb(), [0xff, 0, 0]);
        let mut white = red;
        for _ in 0..100 {
            white = white.nudged(Nudge::Lightness(0.02));
        }
        assert_eq!(white.rgb(), [0xff; 3]);
        // Every colour goes there and back.
        for rgb in [
            [0x2e, 0x34, 0x40],
            [0xbf, 0x61, 0x6a],
            [1, 2, 3],
            [0xfe, 0xfe, 0xff],
        ] {
            assert_eq!(Hsl::of(rgb).rgb(), rgb);
        }
    }

    #[test]
    fn a_name_is_trimmed_short_enough_and_no_other_themes() {
        let own = [nord_of_my_own("Harbour")];
        assert_eq!(name_problem("  Quay  ", &own, None), None);
        assert!(name_problem("   ", &own, None).is_some());
        assert!(name_problem(&"x".repeat(61), &own, None).is_some());
        assert_eq!(name_problem(&"é".repeat(60), &own, None), None);
        assert!(name_problem("a\u{7}b", &own, None).is_some());
        // Not one of the user's own in any capitals, unless it is the one
        // being changed.
        let taken = name_problem("harbour", &own, None).unwrap();
        assert!(taken.contains("already"), "{taken}");
        assert_eq!(name_problem("HARBOUR", &own, Some("Harbour")), None);
        // Never a built-in's, nor HexCode's.
        let built = name_problem("nord", &own, None).unwrap();
        assert!(built.contains("built-in theme called Nord"), "{built}");
        assert!(name_problem("hexcode", &own, Some("Harbour")).is_some());
        // One that has had a built-in one's name since before keeps it.
        assert_eq!(name_problem("Nord", &own, Some("nord")), None);
    }

    #[test]
    fn a_colour_is_named_by_its_label_or_as_the_file_calls_it() {
        assert_eq!(row_named("background"), Some(0));
        assert_eq!(row_named("foreground"), Some(1));
        assert_eq!(row_named("text"), Some(1));
        assert_eq!(row_named("Selection-Text"), Some(5));
        assert_eq!(row_named("selection_foreground"), Some(5));
        assert_eq!(row_named("red"), Some(7));
        assert_eq!(row_named("bright-white"), Some(21));
        assert_eq!(row_named("puce"), None);
        assert_eq!(slug(3), "text-under-cursor");
    }

    #[test]
    fn a_new_name_is_made_unique_with_a_number() {
        let own = [
            nord_of_my_own("Nord (custom)"),
            nord_of_my_own("nord (custom) 2"),
        ];
        assert_eq!(unique_name("Dracula (custom)", &own), "Dracula (custom)");
        assert_eq!(unique_name("Nord (custom)", &own), "Nord (custom) 3");
        assert_eq!(unique_name("Nord", &own), "Nord 2");
        let long = "y".repeat(70);
        let made = unique_name(&long, &own);
        assert_eq!(made.chars().count(), NAME_CHARS);
        let own = [nord_of_my_own(&made)];
        let next = unique_name(&long, &own);
        assert_eq!(next.chars().count(), NAME_CHARS);
        assert!(next.ends_with(" 2"));
    }
}
