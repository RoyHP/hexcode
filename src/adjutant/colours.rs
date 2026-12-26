//! The colours of Adjutant's window: the list is on the app's own dark ground, as
//! the stack of the main window is, and what is chosen on the ground of the theme
//! the terminals are in, taken halfway to black (or of a light one to white): there is
//! much to read there, most of it small. So there are two sets, each made plain enough
//! to read on the ground it is for, whatever the theme.

use crate::theme::{Rgb, Theme, contrast};

/// How far letters stand out from what is behind them at the least, as WCAG has
/// it: those to be read, and what is no letter (a line, an edge).
pub const READ: f64 = 4.5;
pub const SOFT: f64 = 3.0;
/// And as far as it is to be where the grounds allow it: what is read, and what is set
/// back beside that.
const CLEAR: f64 = 11.0;
const CLEAR_SOFT: f64 = 7.0;

/// Behind everything: the ground of the app's windows.
pub const GROUND: Rgb = [11, 12, 15];

/// What is chosen, and what needs the user; that Claude is working; that it is
/// done; a ticket; what is late or wrong; and what waits for an answer.
const BLUE: Rgb = [0x7a, 0xb0, 0xff];
const ORANGE: Rgb = [0xf2, 0x9c, 0x3c];
const GREEN: Rgb = [0x4c, 0xe0, 0x82];
const PURPLE: Rgb = [0xc0, 0x9b, 0xf5];
const RED: Rgb = [0xff, 0x7a, 0x6c];
const AMBER: Rgb = [0xf5, 0xc4, 0x51];
const GREY: Rgb = [0x9a, 0xa0, 0xac];

/// The machines in the settings, in their order there: the first has the blue that
/// every other machine has in the main window. And one that cannot be reached.
const MACHINES: [Rgb; 5] = [
    BLUE,
    [0x7f, 0xd9, 0xc3],
    [0xc9, 0xae, 0xf7],
    [0xf2, 0xac, 0xcb],
    [0xb5, 0xd6, 0x7a],
];
const ON_MACHINE: Rgb = [0x0c, 0x10, 0x18];

/// What something is said to be by its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hue {
    Blue,
    Orange,
    Green,
    Purple,
    Red,
    Amber,
    Grey,
}

impl Hue {
    #[cfg(test)]
    pub const ALL: [Hue; 7] = [
        Hue::Blue,
        Hue::Orange,
        Hue::Green,
        Hue::Purple,
        Hue::Red,
        Hue::Amber,
        Hue::Grey,
    ];

    fn rgb(self) -> Rgb {
        match self {
            Hue::Blue => BLUE,
            Hue::Orange => ORANGE,
            Hue::Green => GREEN,
            Hue::Purple => PURPLE,
            Hue::Red => RED,
            Hue::Amber => AMBER,
            Hue::Grey => GREY,
        }
    }
}

/// The colours for what is on one ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    pub ground: Rgb,
    pub strong: Rgb,
    pub text: Rgb,
    pub soft: Rgb,
    /// A line between two things.
    pub line: Rgb,
    /// A button, and one that is pointed at.
    pub button: Rgb,
    pub pointed: Rgb,
    /// Behind what can be typed into, and its edge.
    pub field: Rgb,
    pub field_edge: Rgb,
    /// Behind what is selected.
    pub picked: Rgb,
    light: bool,
}

pub fn mix(a: Rgb, b: Rgb, part: f32) -> Rgb {
    std::array::from_fn(|i| {
        let (a, b) = (f32::from(a[i]), f32::from(b[i]));
        (a + (b - a) * part).round().clamp(0.0, 255.0) as u8
    })
}

/// A colour moved towards black or white, whichever stands out more from what is
/// behind it, by as little as makes it stand out so far.
pub fn plain(colour: Rgb, behind: Rgb, least: f64) -> Rgb {
    towards(far_from(behind), colour, behind, least)
}

/// Black or white, whichever stands out more from a colour.
fn far_from(behind: Rgb) -> Rgb {
    if contrast([255; 3], behind) >= contrast([0; 3], behind) {
        [255; 3]
    } else {
        [0; 3]
    }
}

fn towards(far: Rgb, colour: Rgb, behind: Rgb, least: f64) -> Rgb {
    (0..=20)
        .map(|step| mix(colour, far, step as f32 / 20.0))
        .find(|colour| contrast(*colour, behind) >= least)
        .unwrap_or(far)
}

impl Set {
    fn of(ground: Rgb, letters: Rgb) -> Self {
        let light = contrast([0; 3], ground) > contrast([255; 3], ground);
        let strong = plain(letters, ground, CLEAR + 1.0);
        let far = far_from(ground);
        // (On a ground halfway between black and white a button is made the other way,
        // or nothing could be read on it.)
        let part = if light { 0.12 } else { 0.15 };
        let button = Some(mix(ground, strong, part))
            .filter(|button| contrast(far, *button) >= READ)
            .unwrap_or_else(|| mix(ground, far.map(|c| 255 - c), part));
        // (Against the harder of the two grounds they are on.)
        let on = |part: f32, least| {
            let harder = if contrast(far, button) < contrast(far, ground) {
                button
            } else {
                ground
            };
            towards(far, mix(ground, strong, part), harder, least)
        };
        // Darker than a dark ground, and lighter than a light one.
        let field = if light {
            mix(ground, [255; 3], 0.6)
        } else {
            mix(ground, [0; 3], 0.55)
        };
        Self {
            ground,
            strong,
            text: on(0.95, CLEAR),
            // (Set back, but small, and much of it is what the user goes by.)
            soft: on(0.62, CLEAR_SOFT),
            line: mix(ground, strong, 0.30),
            button,
            pointed: mix(ground, strong, 0.27),
            field,
            field_edge: mix(ground, strong, 0.42),
            picked: mix(field, BLUE, 0.35),
            light,
        }
    }

    /// A colour as letters are written in it on this ground.
    pub fn ink(&self, hue: Hue) -> Rgb {
        plain(hue.rgb(), self.ground, READ)
    }

    /// A tag in a colour: the letters, and what is behind them.
    pub fn tag(&self, hue: Hue) -> (Rgb, Rgb) {
        let behind = mix(self.ground, hue.rgb(), if self.light { 0.28 } else { 0.24 });
        (plain(hue.rgb(), behind, READ), behind)
    }

    /// The tag of a machine: the one at that place in the settings, or this Mac.
    pub fn machine(&self, at: Option<usize>, down: bool) -> (Rgb, Rgb) {
        match at {
            // (Grey, with the word for it: in amber, as the main window has it, it would be
            // taken for a session that works or asks.)
            _ if down => {
                let behind = mix(self.ground, self.strong, 0.12);
                (plain(self.soft, behind, READ), behind)
            }
            Some(at) => (ON_MACHINE, MACHINES[at % MACHINES.len()]),
            None => {
                let behind = mix(self.ground, self.strong, 0.24);
                (plain(self.text, behind, READ), behind)
            }
        }
    }

    /// The bar that heads a section, and its letters.
    pub fn bar(&self, hue: Hue) -> (Rgb, Rgb) {
        let part = if hue == Hue::Grey { 0.17 } else { 0.24 };
        let behind = mix(self.ground, hue.rgb(), part);
        (plain(mix(hue.rgb(), [255; 3], 0.25), behind, READ), behind)
    }
}

/// All of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colours {
    /// On the app's ground, and on that of what is chosen.
    pub around: Set,
    pub pane: Set,
    /// Within a field that is typed into.
    pub field: Set,
    /// The line round what is chosen.
    pub outline: Rgb,
    /// The one button that hands over: the letters, behind them, and behind them
    /// while it is pointed at.
    pub hand_over: (Rgb, Rgb, Rgb),
}

impl Colours {
    /// A button for what is most likely wanted: the letters, and behind them.
    pub fn first(&self, pointed: bool) -> (Rgb, Rgb) {
        let blue = [0x2f, 0x66, 0xb8];
        let behind = if pointed {
            mix(blue, [255; 3], 0.07)
        } else {
            blue
        };
        ([255; 3], behind)
    }

    pub fn of(theme: &Theme) -> Self {
        let around = Set::of(GROUND, [0xe8, 0xea, 0xee]);
        let end = 255 - far_from(theme.background)[0];
        let pane = Set::of(mix(theme.background, [end; 3], 0.5), theme.foreground);
        let field = Set::of(pane.field, theme.foreground);
        // (Seen against both grounds it runs between.)
        let outline = [BLUE, mix(BLUE, [0; 3], 0.25), mix(BLUE, [255; 3], 0.3)]
            .into_iter()
            .find(|blue| contrast(*blue, pane.ground) >= 1.8 && contrast(*blue, GROUND) >= SOFT)
            .unwrap_or(BLUE);
        Self {
            around,
            pane,
            field,
            outline,
            hand_over: ([0x14, 0x10, 0x0a], ORANGE, mix(ORANGE, [255; 3], 0.2)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    /// Every theme there is, and some of a user's own: a light one, one that is
    /// hard to read, and grounds of one colour.
    fn every() -> Vec<Theme> {
        let mut themes: Vec<Theme> = theme::all().to_vec();
        let base = theme::named(None).clone();
        for (background, foreground) in [
            ([0xff, 0xff, 0xff], [0x20, 0x20, 0x20]),
            ([0xfd, 0xf6, 0xe3], [0x65, 0x7b, 0x83]),
            ([0x80, 0x80, 0x80], [0x90, 0x90, 0x90]),
            ([0x7a, 0xb0, 0xff], [0x00, 0x00, 0x00]),
            ([0xf2, 0x9c, 0x3c], [0xff, 0xff, 0xff]),
            ([0x00, 0x00, 0x00], [0x30, 0x30, 0x30]),
        ] {
            let mut theme = base.clone();
            (theme.background, theme.foreground) = (background, foreground);
            themes.push(theme);
        }
        themes
    }

    #[test]
    fn everything_can_be_read_in_every_theme() {
        for theme in every() {
            let c = Colours::of(&theme);
            for set in [&c.around, &c.pane, &c.field] {
                let name = &theme.name;
                let read = |ink: Rgb, behind: Rgb, what: &str| {
                    assert!(contrast(ink, behind) >= READ - 0.01, "{name}: {what}");
                };
                read(set.strong, set.ground, "strong");
                read(set.text, set.ground, "text");
                read(set.text, set.button, "on a button");
                for at in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)] {
                    for down in [false, true] {
                        let (ink, behind) = set.machine(at, down);
                        read(ink, behind, "a machine");
                    }
                }
                read(set.soft, set.ground, "set back");
                for hue in Hue::ALL {
                    read(set.ink(hue), set.ground, "a colour");
                    let (ink, behind) = set.tag(hue);
                    read(ink, behind, "a tag");
                    let (ink, behind) = set.bar(hue);
                    read(ink, behind, "a bar");
                }
            }
            // (What is chosen is further from its letters than a terminal is.)
            let far = far_from(theme.background);
            assert!(contrast(far, c.pane.ground) >= contrast(far, theme.background));
            assert!(contrast(c.outline, GROUND) >= SOFT, "{}", theme.name);
            for pointed in [false, true] {
                let (ink, behind) = c.first(pointed);
                assert!(contrast(ink, behind) >= READ);
            }
            let (ink, behind, pointed) = c.hand_over;
            assert!(contrast(ink, behind) > 7.0 && contrast(ink, pointed) > 7.0);
        }
    }
}
