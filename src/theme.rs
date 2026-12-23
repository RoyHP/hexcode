//! The colours the terminals are drawn in: HexCode's own, or one of the
//! themes built into the app.
//!
//! The themes come from the iTerm2-Color-Schemes project, the same files
//! Ghostty ships, made into one small file by `scripts/themes.py` and
//! compiled in: nothing is read from Ghostty or from anywhere else on the
//! Mac. Only the dark ones are kept, and only those whose author's
//! licence (MIT, or one as free) was found at their source; the script's
//! header says how it tells, and THIRD-PARTY-NOTICES.md names each with
//! its copyright. A theme gives a terminal its background and
//! text, the sixteen colours programs name, and most give the cursor and a
//! selection colours of their own. The other 240 colours a program can
//! name are the same in every theme: the usual cube and greys.
//!
//! "HexCode" is first: what the terminals have always looked like, the
//! core's own sixteen on a grey-blue. It is what a settings file that
//! names no theme, or one there is no such theme as, gets.
//!
//! Themes of the user's own (`custom`) are kept in the settings file. One
//! of them chosen is written there as `custom:` and its name, so that it
//! never stands for a built-in one of the same name, which may come with
//! a later version: a plain name is always a built-in one's, and HexCode
//! always HexCode's colours.

use std::{borrow::Cow, sync::OnceLock};

use libghostty_vt::style::{Palette, RgbColor};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub type Rgb = [u8; 3];

/// What `scripts/themes.py` made: one theme a line.
const DATA: &str = include_str!("theme/themes.txt");

pub mod custom;

/// The name HexCode's own colours go by in the list and in the file.
pub const HEXCODE: &str = "HexCode";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    /// The built-in ones' are in the program; one of the user's own is
    /// theirs.
    pub name: Cow<'static, str>,
    pub background: Rgb,
    pub foreground: Rgb,
    /// The sixteen colours programs name: black, red, green, yellow, blue,
    /// magenta, cyan and white, then the same brighter.
    pub palette: [Rgb; 16],
    /// Whether the sixteen are the theme's own, rather than the core's.
    own_palette: bool,
    /// What the theme gives, where it gives it. Without them the cursor is
    /// the colour of the text, what is under it the colour of what is
    /// behind it, and a selection turns its cells' colours about.
    pub cursor: Option<Rgb>,
    pub cursor_text: Option<Rgb>,
    pub selection: Option<Rgb>,
    pub selection_text: Option<Rgb>,
}

impl Theme {
    #[cfg(test)]
    pub fn is_hexcode(&self) -> bool {
        self.name == HEXCODE
    }

    /// The 256 colours to give the terminal: the theme's sixteen and the
    /// usual rest. None for HexCode, whose are the core's own.
    pub fn palette_256(&self) -> Option<Palette> {
        if !self.own_palette {
            return None;
        }
        let mut all = Palette::default();
        for (to, from) in all.0.iter_mut().zip(self.palette) {
            *to = color(from);
        }
        Some(all)
    }

    /// What a selection looks like on plain text: behind it, and the text.
    pub fn selection_colours(&self) -> (Rgb, Rgb) {
        match self.selection {
            Some(behind) => (behind, self.selection_text.unwrap_or(self.foreground)),
            None => (self.foreground, self.background),
        }
    }

    /// The cursor, and the text under a block of it.
    pub fn cursor_colours(&self) -> (Rgb, Rgb) {
        (
            self.cursor.unwrap_or(self.foreground),
            self.cursor_text.unwrap_or(self.background),
        )
    }

    /// Whether it gives every colour as the other does, whatever either
    /// is called: a theme tried under another name is nothing to draw
    /// again for.
    pub fn same_colours(&self, other: &Theme) -> bool {
        self.background == other.background
            && self.foreground == other.foreground
            && self.palette == other.palette
            && self.own_palette == other.own_palette
            && self.cursor == other.cursor
            && self.cursor_text == other.cursor_text
            && self.selection == other.selection
            && self.selection_text == other.selection_text
    }

    /// Whether its background is a light one: what programs that ask are
    /// told (and are told again when it changes). None built in is; one
    /// of the user's own may be.
    pub fn is_light(&self) -> bool {
        luminance(self.background) > LIGHT_ABOVE
    }
}

/// Where black and white text stand out equally from a background, by
/// its luminance: above it a background is light. The script that makes
/// the file leaves out every theme whose background is.
const LIGHT_ABOVE: f64 = 0.179_128_784_747_792;

/// A colour's relative luminance, as WCAG works it out.
fn luminance(rgb: Rgb) -> f64 {
    let channel = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgb[0]) + 0.7152 * channel(rgb[1]) + 0.0722 * channel(rgb[2])
}

/// How far one colour stands out from another, as WCAG works it out: from 1,
/// not at all, to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn color(rgb: Rgb) -> RgbColor {
    RgbColor {
        r: rgb[0],
        g: rgb[1],
        b: rgb[2],
    }
}

/// HexCode's own: Ghostty's background and white text, as the terminals
/// have always had.
fn hexcode() -> Theme {
    let core = Palette::default();
    Theme {
        name: Cow::Borrowed(HEXCODE),
        background: [0x28, 0x2c, 0x34],
        foreground: [0xff, 0xff, 0xff],
        palette: std::array::from_fn(|i| [core.0[i].r, core.0[i].g, core.0[i].b]),
        own_palette: false,
        cursor: None,
        cursor_text: None,
        selection: None,
        selection_text: None,
    }
}

fn hex(text: &str) -> Option<Option<Rgb>> {
    if text == "-" {
        return Some(None);
    }
    if text.len() != 6 || !text.is_ascii() {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).ok();
    Some(Some([byte(0)?, byte(2)?, byte(4)?]))
}

/// A line of the file as a theme; None if it is not one.
fn parse(line: &'static str) -> Option<Theme> {
    let (name, colours) = line.split_once('\t')?;
    let colours: Vec<Option<Rgb>> = colours.split(' ').map(hex).collect::<Option<_>>()?;
    let [background, foreground, rest @ ..] = &colours[..] else {
        return None;
    };
    let (sixteen, [cursor, cursor_text, selection, selection_text]) = rest.split_at_checked(16)?
    else {
        return None;
    };
    let mut palette = [[0; 3]; 16];
    for (to, from) in palette.iter_mut().zip(sixteen) {
        *to = (*from)?;
    }
    (!name.is_empty() && name != HEXCODE).then_some(Theme {
        name: Cow::Borrowed(name),
        background: (*background)?,
        foreground: (*foreground)?,
        palette,
        own_palette: true,
        cursor: *cursor,
        cursor_text: *cursor_text,
        selection: *selection,
        selection_text: *selection_text,
    })
}

/// A name as it is sorted and looked for: in small letters, and without
/// accents, so that "Ōmisoka" goes among the O's and is found by
/// "omisoka". (Letters with a stroke or a tail of their own, which do not
/// come apart into a letter and its mark, are given their plain letter.)
pub fn folded(name: &str) -> String {
    name.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ł' => 'l',
            'ŋ' => 'n',
            'ø' => 'o',
            'đ' | 'ð' => 'd',
            'ħ' => 'h',
            'ı' => 'i',
            other => other,
        })
        .collect()
}

/// Every theme there is: HexCode first, then the rest by name, whatever
/// their capitals.
pub fn all() -> &'static [Theme] {
    static ALL: OnceLock<Vec<Theme>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut themes: Vec<Theme> = DATA
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .filter_map(|line| {
                let theme = parse(line);
                if theme.is_none() {
                    log::warn!("a built-in theme could not be read: {line:?}");
                }
                theme
            })
            .collect();
        themes.sort_by_cached_key(|theme| folded(&theme.name));
        themes.insert(0, hexcode());
        themes
    })
}

/// The theme of that name, as it is written or in other capitals.
pub fn find(name: &str) -> Option<&'static Theme> {
    let all = all();
    all.iter().find(|theme| theme.name == name).or_else(|| {
        all.iter()
            .find(|theme| theme.name.eq_ignore_ascii_case(name))
    })
}

/// The theme the settings name: HexCode's colours if they name none, or
/// one there is not.
pub fn named(name: Option<&str>) -> &'static Theme {
    name.and_then(find).unwrap_or(&all()[0])
}

/// What the settings file says before the name of a theme of the user's
/// own, when it is the one in use.
pub const CUSTOM: &str = "custom:";

/// What the settings file is to say for a theme in use: a built-in one's
/// name, or one of the user's own (`own`) after `CUSTOM`.
pub fn choice(name: &str, own: bool) -> String {
    if own {
        format!("{CUSTOM}{name}")
    } else {
        name.to_owned()
    }
}

/// The user's own theme of that name, as it is written or in other
/// capitals.
pub fn find_own<'a>(name: &str, own: &'a [custom::Custom]) -> Option<&'a custom::Custom> {
    own.iter()
        .find(|custom| custom.theme.name == name)
        .or_else(|| {
            own.iter()
                .find(|custom| custom.theme.name.eq_ignore_ascii_case(name))
        })
}

/// The theme the settings name (see `choice`): HexCode's colours if they
/// name none, or one there is not. A plain name with no built-in theme
/// of its own is also looked for among the user's own, as a file written
/// before `CUSTOM` was may name one.
pub fn chosen<'a>(name: Option<&str>, own: &'a [custom::Custom]) -> &'a Theme {
    let found = name.and_then(|name| match name.strip_prefix(CUSTOM) {
        Some(mine) => find_own(mine, own).map(|custom| &custom.theme),
        None => find(name).or_else(|| find_own(name, own).map(|custom| &custom.theme)),
    });
    found.unwrap_or_else(|| named(None))
}

/// Whether what the settings say is in use (`choice`) is that theme of
/// the user's own, as `chosen` reads it.
pub fn names_own(choice: &str, name: &str) -> bool {
    match choice.strip_prefix(CUSTOM) {
        Some(mine) => mine.eq_ignore_ascii_case(name),
        None => find(choice).is_none() && choice.eq_ignore_ascii_case(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_light(theme: &Theme) -> bool {
        theme.is_light()
    }

    #[test]
    fn every_line_of_the_file_is_a_theme_with_all_its_colours() {
        let lines = DATA
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .count();
        assert_eq!(lines, 354);
        // All of them read, and HexCode besides.
        assert_eq!(all().len(), lines + 1);
        for theme in &all()[1..] {
            assert!(theme.palette_256().is_some(), "{}", theme.name);
            assert_ne!(theme.background, theme.foreground, "{}", theme.name);
            // A name is shown a character a cell: nothing in it that would
            // not be, or would pair up with the next (a flag).
            assert!(
                !theme.name.chars().any(|c| c.is_control()
                    || ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
                    || ('\u{200b}'..='\u{200f}').contains(&c)
                    || ('\u{202a}'..='\u{202e}').contains(&c)),
                "{}",
                theme.name
            );
            assert_eq!(theme.name, theme.name.trim());
            // A selection can be seen, and so can the cursor.
            assert_ne!(theme.selection, Some(theme.background), "{}", theme.name);
            assert_ne!(theme.cursor, Some(theme.background), "{}", theme.name);
        }
        // The file says where it came from.
        assert!(DATA.lines().next().unwrap().contains("scripts/themes.py"));
        assert!(DATA.contains("iTerm2-Color-Schemes at commit "));
    }

    #[test]
    fn the_file_is_small() {
        assert!(DATA.len() < 100 * 1024, "{} bytes", DATA.len());
    }

    #[test]
    fn hexcode_comes_first_and_the_rest_by_name_whatever_their_capitals() {
        let all = all();
        assert!(all[0].is_hexcode());
        let names: Vec<String> = all[1..].iter().map(|t| folded(&t.name)).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        assert_eq!(all.iter().filter(|t| t.is_hexcode()).count(), 1);
        // Accents and strokes count for nothing.
        assert_eq!(folded("Ōmisoka Quiet"), "omisoka quiet");
        assert_eq!(folded("Łowicz Wycinanka"), "lowicz wycinanka");
        assert_eq!(folded("Yolŋu"), "yolnu");
        let at = |name: &str| all.iter().position(|t| t.name == name).unwrap();
        let first = |letter: char| {
            all.iter()
                .position(|t| folded(&t.name).starts_with(letter))
                .unwrap()
        };
        assert!((first('o')..first('p')).contains(&at("Ōmisoka Quiet")));
    }

    #[test]
    fn no_name_or_an_unknown_one_is_hexcodes_colours_exactly() {
        for name in [None, Some("no such theme"), Some(""), Some("dark")] {
            let theme = named(name);
            assert!(theme.is_hexcode());
            assert_eq!(theme.background, [0x28, 0x2c, 0x34]);
            assert_eq!(theme.foreground, [0xff, 0xff, 0xff]);
            // The core's own sixteen, untouched, and nothing of its own
            // for the cursor or a selection.
            assert!(theme.palette_256().is_none());
            assert_eq!(theme.cursor, None);
            assert_eq!(theme.selection, None);
        }
        assert_eq!(named(Some("HexCode")).name, HEXCODE);
    }

    #[test]
    fn a_theme_is_found_by_its_name_in_any_capitals() {
        let nord = find("Nord").unwrap();
        assert_eq!(nord.background, [0x2e, 0x34, 0x40]);
        assert_eq!(nord.foreground, [0xd8, 0xde, 0xe9]);
        assert_eq!(nord.palette[1], [0xbf, 0x61, 0x6a]);
        assert!(std::ptr::eq(find("nord").unwrap(), nord));
        assert!(std::ptr::eq(named(Some("NORD")), nord));
        // Its 256: its sixteen, then the cube and greys as ever.
        let palette = nord.palette_256().unwrap();
        assert_eq!(palette.0[1], color([0xbf, 0x61, 0x6a]));
        assert_eq!(palette.0[16], Palette::default().0[16]);
        assert_eq!(palette.0[255], Palette::default().0[255]);
    }

    #[test]
    fn the_popular_themes_are_there_in_their_own_colours() {
        // Dracula as its authors keep it for Ghostty.
        let dracula = find("Dracula").unwrap();
        assert_eq!(dracula.background, [0x28, 0x2a, 0x36]);
        assert_eq!(dracula.foreground, [0xf8, 0xf8, 0xf2]);
        assert_eq!(dracula.palette[5], [0xff, 0x79, 0xc6]);
        // Solarized exactly as its README documents it: base03 behind
        // base0, its sixteen where the table's terminal column puts them,
        // and base1 on base02 for a selection.
        let solarized = find("Solarized Dark").unwrap();
        assert_eq!(solarized.background, [0x00, 0x2b, 0x36]);
        assert_eq!(solarized.foreground, [0x83, 0x94, 0x96]);
        assert_eq!(solarized.palette[0], [0x07, 0x36, 0x42]);
        assert_eq!(solarized.palette[1], [0xdc, 0x32, 0x2f]);
        assert_eq!(solarized.palette[4], [0x26, 0x8b, 0xd2]);
        assert_eq!(solarized.palette[8], [0x00, 0x2b, 0x36]);
        assert_eq!(solarized.palette[13], [0x6c, 0x71, 0xc4]);
        assert_eq!(solarized.palette[15], [0xfd, 0xf6, 0xe3]);
        assert_eq!(solarized.selection, Some([0x07, 0x36, 0x42]));
        assert_eq!(solarized.cursor, None);
        // Gruvbox's dark0 and light1, and its harder dark0_hard.
        let gruvbox = find("Gruvbox Dark").unwrap();
        assert_eq!(gruvbox.background, [0x28, 0x28, 0x28]);
        assert_eq!(gruvbox.foreground, [0xeb, 0xdb, 0xb2]);
        assert_eq!(
            find("Gruvbox Dark Hard").unwrap().background,
            [0x1d, 0x20, 0x21]
        );
        // TokyoNight, under Apache 2.0, and its dark kin; its Day is light.
        let tokyo = find("TokyoNight").unwrap();
        assert_eq!(tokyo.background, [0x1a, 0x1b, 0x26]);
        assert_eq!(tokyo.foreground, [0xc0, 0xca, 0xf5]);
        for name in ["TokyoNight Moon", "TokyoNight Night", "TokyoNight Storm"] {
            assert!(find(name).is_some(), "{name}");
        }
        assert!(find("TokyoNight Day").is_none());
    }

    #[test]
    fn only_dark_themes_are_built_in() {
        assert!(all().iter().all(|theme| !is_light(theme)));
        // The line falls where black and white text stand out alike.
        assert!(luminance([0xff, 0xff, 0xff]) > LIGHT_ABOVE);
        assert!(luminance([0x75; 3]) < LIGHT_ABOVE);
        assert!(luminance([0x76; 3]) > LIGHT_ABOVE);
        let contrast = |a: f64, b: f64| (a.max(b) + 0.05) / (a.min(b) + 0.05);
        let (black, white) = (contrast(LIGHT_ABOVE, 0.0), contrast(LIGHT_ABOVE, 1.0));
        assert!((black - white).abs() < 1e-4);
        // Light ones are not in the list: they are not found by name.
        assert!(find("Catppuccin Latte").is_none());
        assert!(named(Some("Catppuccin Latte")).is_hexcode());
    }

    #[test]
    fn hexcode_and_a_theme_without_its_own_say_what_a_selection_and_the_cursor_look_like() {
        let hexcode = named(None);
        assert_eq!(hexcode.selection_colours(), ([0xff; 3], [0x28, 0x2c, 0x34]));
        assert_eq!(hexcode.cursor_colours(), ([0xff; 3], [0x28, 0x2c, 0x34]));
        let nord = find("Nord").unwrap();
        assert_eq!(nord.selection_colours().0, nord.selection.unwrap());
    }
}
