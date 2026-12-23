//! The colours a page is drawn in: worked out of the theme the terminals are
//! in, so that it looks as they do, on a dark ground and on a light one.
//!
//! The theme gives its ground, its text and the sixteen colours programs name.
//! What is set apart by a colour has one of those, moved towards the colour of
//! the text for as long as it is not plain enough to read on what is behind it.

use super::blocks::Ink;
use crate::theme::{Rgb, Theme, contrast};

/// How far a letter is to stand out from what is behind it, at the least (as
/// WCAG has it); and what is there to be seen and not to be read.
const READ: f64 = 4.5;
const SEEN: f64 = 2.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colours {
    pub page: Rgb,
    pub text: Rgb,
    /// What is bold, and so stands out.
    pub strong: Rgb,
    /// Behind code, within a line and by itself; and behind the heads of a
    /// table.
    pub code: Rgb,
    pub block: Rgb,
    /// Behind a heading of the first kind.
    pub title: Rgb,
    /// What is selected: what is behind it, and the text if that changes.
    pub picked: (Rgb, Option<Rgb>),
    /// Set back a little, and as much as something can be that is not to be
    /// read.
    soft: Rgb,
    faint: Rgb,
    red: Rgb,
    green: Rgb,
    yellow: Rgb,
    blue: Rgb,
    magenta: Rgb,
    cyan: Rgb,
}

fn mix(a: Rgb, b: Rgb, part: f32) -> Rgb {
    std::array::from_fn(|i| {
        let (a, b) = (f32::from(a[i]), f32::from(b[i]));
        (a + (b - a) * part).round().clamp(0.0, 255.0) as u8
    })
}

/// A colour made plain enough to be told from what is behind it, by as little
/// as will do of the one that is known to be.
fn plain(colour: Rgb, behind: Rgb, text: Rgb, least: f64) -> Rgb {
    (0..=20)
        .map(|step| mix(colour, text, step as f32 / 20.0))
        .find(|colour| contrast(*colour, behind) >= least)
        .unwrap_or(text)
}

impl Colours {
    pub fn of(theme: &Theme) -> Self {
        let (page, strong) = (theme.background, theme.foreground);
        let block = mix(page, strong, 0.07);
        let code = mix(page, strong, 0.13);
        // (Told against the ground that is nearest to it of those it is on.)
        let read = |colour: Rgb| plain(colour, code, strong, READ);
        // (Of the two of each colour, the one that is plainer.)
        let named = |n: usize| {
            let (one, other) = (theme.palette[n], theme.palette[n + 8]);
            let far = |colour| contrast(colour, page);
            read(if far(other) > far(one) { other } else { one })
        };
        let [red, green, yellow, blue, magenta, cyan] = [1, 2, 3, 4, 5, 6].map(named);
        let picked = match theme.selection {
            Some(behind) => (behind, theme.selection_text),
            None => (mix(page, blue, 0.35), None),
        };
        // (As much of it as leaves what is written on it to be read.)
        let least = contrast(strong, page).min(READ);
        let title = (0..=24)
            .rev()
            .map(|part| mix(page, blue, part as f32 / 100.0));
        let title = title
            .into_iter()
            .find(|title| contrast(strong, *title) >= least);
        Self {
            page,
            text: read(mix(page, strong, 0.88)),
            strong,
            code,
            block,
            title: title.unwrap_or(page),
            picked,
            soft: read(mix(page, strong, 0.55)),
            faint: plain(mix(page, strong, 0.32), page, strong, SEEN),
            red,
            green,
            yellow,
            blue,
            magenta,
            cyan,
        }
    }

    pub fn ink(&self, ink: Ink) -> Rgb {
        match ink {
            Ink::Text | Ink::Idle => self.text,
            Ink::Head1 => self.strong,
            Ink::Head2 | Ink::Link | Ink::Marker | Ink::Word | Ink::Note => self.blue,
            Ink::Head3 => self.cyan,
            Ink::Head4 | Ink::Html | Ink::Comment => self.soft,
            Ink::Code | Ink::Warning => self.yellow,
            Ink::Done | Ink::Quoted | Ink::Tip => self.green,
            Ink::Number | Ink::Important => self.magenta,
            Ink::Caution => self.red,
            Ink::Faint => self.faint,
        }
    }
}
