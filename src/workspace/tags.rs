//! The tags about the focused window: small buttons in a row above it and
//! under it, each with its shortcut; and what is only read, in the title
//! bar's row: the version, and how much of each machine's subscription is
//! used.
//!
//! Those above the window share a row with the window's own label, which
//! comes first: in a narrow window they are cut down to their shortcuts,
//! and then go (see `tag_text`), but for the offer of an update. A tag is
//! known by a number, its place in `Workspace::tags`. What a click on one
//! does is in `mouse`, and what the figures of the readout are in `usage`.

use super::*;

pub(super) const TAG_FACE: [u8; 3] = [0x2a, 0x2f, 0x3a];
/// How much the version in the title bar's row is dimmed. The usage
/// readout beside it is as quiet, but for what is worth noticing in it.
const VERSION_DIM: f32 = 0.45;
/// The usage readout keeps this far, in points, from the window's left
/// edge, where the window's own buttons are, and from the version.
pub(super) const TITLE_BUTTONS: f32 = 92.0;
const USAGE_GAP: f32 = 8.0;

/// The usage readout in the title bar's row, left of the version: how
/// much of each machine's subscription is used.
#[derive(Default)]
pub(super) struct Readout {
    /// What it says with nothing pointed at. The pointer is tested against
    /// this, so that what is under it does not move when the text does.
    pub(super) plain: Vec<usage::Span>,
    /// What it says now: the same, or while a machine is pointed at, when
    /// that machine's windows reset.
    pub(super) shown: Vec<usage::Span>,
    pub(super) label: Option<Label>,
}

/// The colour of a piece of the usage readout. Its plain text is as quiet
/// as the version beside it; a machine not heard from lately is dimmer.
fn usage_color(ink: usage::Ink, stale: bool) -> [u8; 3] {
    let (color, level) = match ink {
        usage::Ink::Quiet => (LABEL_COLOR, 1.0 - VERSION_DIM),
        usage::Ink::Here => (LABEL_COLOR, 0.4),
        usage::Ink::Remote => (CHIP_REMOTE, 0.8),
        usage::Ink::High => (METER_HIGH, 1.0),
        usage::Ink::Full => (METER_FULL, 1.0),
    };
    let level = if stale { level * 0.55 } else { level };
    color.map(|c| (f32::from(c) * level).round() as u8)
}

/// The cells of the usage readout.
pub(super) fn usage_cells(line: &[usage::Span]) -> Vec<Cell> {
    use crate::session::char_cells;
    let mut cells = Vec::new();
    let mut x = 0u16;
    for span in line {
        let fg = usage_color(span.ink, span.stale);
        for c in span.text.chars() {
            let width = char_cells(c);
            if c != ' ' {
                cells.push(Cell {
                    x,
                    text: CellText::Char(c),
                    fg,
                    bg: None,
                    flags: if width == 2 { cell_flags::WIDE } else { 0 },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                });
            }
            x += width;
        }
    }
    cells
}

/// The tag that lists the saved prompts. It alone is under the focused
/// window, below where a session is typed into: what is picked from it is
/// added to what is being typed there.
pub(super) const PROMPTS_TAG: usize = 0;
/// Which of the tags above the focused window is the offer of an update.
pub(super) const UPDATE_TAG: usize = 4;
/// And which says what version of the app this is. It is only read, and
/// goes in the window's title bar row, at its far end, when the window has
/// one; otherwise it is the outermost of the tags.
pub(super) const VERSION_TAG: usize = 5;
/// The tags above the window in the order they are laid out, leftwards
/// from the corner: the version outermost (unless it is in the title bar),
/// an update beside it, then the everyday ones.
const TAG_ORDER: [usize; 7] = [VERSION_TAG, UPDATE_TAG, 1, 2, 3, SETTINGS_TAG, OPTIONS_TAG];
/// The tag that opens the settings: the innermost of the everyday ones.
pub(super) const SETTINGS_TAG: usize = 6;
/// The tag that opens the focused session's options. It is there only
/// for a Claude session.
pub(super) const OPTIONS_TAG: usize = 7;
/// The tag that starts and stops dictation (see `dictating`): under the
/// focused window, after the one for the prompts.
pub(super) const DICTATE_TAG: usize = 8;
/// The tag that says how much has changed in the focused session's project,
/// and opens the panel about that (see `changes`): under the focused window,
/// at its other end.
pub(super) const CHANGES_TAG: usize = 9;
pub(super) const UPDATE_FACE: [u8; 3] = [0x4c, 0xe0, 0x82];
pub(super) const UPDATE_TRACK: [u8; 3] = [0x34, 0xa8, 0x62];

impl Workspace {
    /// Where the usage readout may go: the title bar's row, between the
    /// window's own buttons at its left and the version at its right.
    /// Returns its right edge and how many cells there is room for. With
    /// no title bar there is no such row, and no readout.
    pub(super) fn usage_room(&self) -> Option<(f32, usize)> {
        if self.top_inset <= 0.0 {
            return None;
        }
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let version = self.tag_text(VERSION_TAG).chars().count() as f32 * cell;
        let right = self.viewport.0 as f32 - (10.0 + USAGE_GAP) * self.scale - version;
        let left = TITLE_BUTTONS * self.scale;
        Some((right, ((right - left) / cell.max(1.0)).max(0.0) as usize))
    }

    /// What the usage readout says in `room` cells: how much is used, or
    /// while a machine is pointed at, when that machine's windows reset
    /// (if that is known, and fits).
    pub(super) fn usage_shown(&self, readings: &[usage::Reading], room: usize) -> Vec<usage::Span> {
        let resets = match self.hover {
            Hover::Usage(index) => usage::resets_line(readings, index, room),
            _ => Vec::new(),
        };
        if resets.is_empty() {
            usage::line(readings, room)
        } else {
            resets
        }
    }

    /// Where the usage readout is drawn: ending just left of the version,
    /// on the same line.
    pub(super) fn usage_params(&self) -> Option<(&Label, TileParams)> {
        let label = self.readout.label.as_ref()?;
        let (right, _) = self.usage_room()?;
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * self.layout.label_scale;
        let center = Vec2::new(right - size.x / 2.0, self.top_inset / 2.0);
        Some((label, TileParams::plain(center.round().extend(0.0), size)))
    }

    /// Which machine's figures in the usage readout a point is on.
    pub(super) fn usage_at(&self, point: Vec2) -> Option<usize> {
        let (right, _) = self.usage_room()?;
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let left = right - usage::width(&self.readout.plain) as f32 * cell;
        let inside = (left..right).contains(&point.x) && (0.0..self.top_inset).contains(&point.y);
        inside
            .then(|| usage::reading_at(&self.readout.plain, ((point.x - left) / cell) as usize))
            .flatten()
    }

    /// How many cells of the line above the focused window its label is
    /// to have before the tags have any: what it always has, or all it
    /// takes while it says something that is to be read to its end (see
    /// `Slot::to_be_read`), `margin` being what is kept clear between the
    /// two.
    fn label_wants(&self, margin: usize) -> usize {
        use crate::session::text_cells;
        // Enough for a name and some of a title.
        const LABEL: usize = 30;
        let Some(slot) = self.active.and_then(|id| self.slot(id)) else {
            return LABEL;
        };
        let Some(said) = slot.to_be_read() else {
            return LABEL;
        };
        let text = slot.label_text();
        let chip = (text.chip.as_ref()).map_or(0, |(machine, ..)| text_cells(machine) + 3);
        let meter = text.meter().map_or(0, |(meter, _)| text_cells(&meter) + 2);
        let name = text_cells(&text.name) + 3;
        LABEL.max(chip + name + text_cells(said) + meter + margin)
    }

    /// The text of a tag above the focused window. In a narrow window the
    /// tags shrink to their shortcuts, and in a very narrow one they go
    /// (empty text), so the window's own label always has room; and so
    /// they do for as long as the label has something to say that is to be
    /// read whole. The tag
    /// under the window has its strip to itself, and is only cut short
    /// under a window hardly wider than it is.
    pub(super) fn tag_text(&self, index: usize) -> String {
        // Cells across the focused window, less what the label needs.
        const LABEL: usize = 30;
        const FULL: usize = 62;
        const SHORT: usize = 25;
        // And what the tag under the window needs for itself.
        const ALONE: (usize, usize) = (16, 6);
        // What the tag for a session's options adds to the row, in full
        // and cut short, where the focused session has options.
        const OPTIONS: (usize, usize) = (13, 5);
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let room = (self.layout.tile.0 / cell.max(1.0)) as usize;
        // An update is said whenever there is one, cut short if the window
        // is too narrow for all of it; the everyday tags make way for it.
        let label = self.updater.as_ref().and_then(Updater::label);
        // (A development build can be told what to say here, to picture a
        // download without there being one.)
        #[cfg(debug_assertions)]
        let label = label.or_else(|| std::env::var("HEXCODE_UPDATE_LABEL").ok());
        let update: String = label
            .map(|label| {
                let most = room.saturating_sub(LABEL).max(12);
                if label.chars().count() <= most {
                    label
                } else {
                    let kept: String = label.trim_end().chars().take(most - 2).collect();
                    format!("{kept}… ")
                }
            })
            .unwrap_or_default();
        if index == UPDATE_TAG {
            return update;
        }
        let room = room.saturating_sub(update.chars().count());
        if index == VERSION_TAG {
            return format!(" v{} ", crate::update::VERSION);
        }
        if index == PROMPTS_TAG {
            let across = (self.layout.tile.0 / cell.max(1.0)) as usize;
            return match across {
                n if n >= ALONE.0 => " prompts ⌘P ",
                n if n >= ALONE.1 => " ⌘P ",
                _ => "",
            }
            .to_owned();
        }
        // The tag for dictation shares that strip: in full where both
        // fit in full, and cut short before the one for the prompts is.
        if index == DICTATE_TAG {
            let across = (self.layout.tile.0 / cell.max(1.0)) as usize;
            let words = self.dictation_tag(crate::popout::Win::Main);
            let full = ALONE.0 + words.full.chars().count() + 4;
            return dictating::celled(words.fit(across, full, ALONE.0 + 10));
        }
        // And the one for the changes has what those two leave.
        if index == CHANGES_TAG {
            return self.changes_tag();
        }
        // A session's options are offered only where it has some, and
        // only then do the others make room for that tag.
        let offered = self.options_offered().is_some();
        if index == OPTIONS_TAG && !offered {
            return String::new();
        }
        let (full_cells, short_cells) = if offered {
            (FULL + OPTIONS.0, SHORT + OPTIONS.1)
        } else {
            (FULL, SHORT)
        };
        let label = self.label_wants((48.0 * self.scale / cell.max(1.0)).ceil() as usize);
        let (full, short) = match index {
            1 if self.split => (" one window ⌘D ", " ⌘D "),
            1 => (" two windows ⌘D ", " ⌘D "),
            2 => (" machines ⌘M ", " ⌘M "),
            SETTINGS_TAG => (" settings ⌘, ", " ⌘, "),
            OPTIONS_TAG => (" options ⌘I ", " ⌘I "),
            _ => (" history ⌘R ", " ⌘R "),
        };
        if room >= label + full_cells {
            full.to_owned()
        } else if room >= label + short_cells {
            short.to_owned()
        } else {
            String::new()
        }
    }

    /// Where a tag sits: in a row above the active window's top-right
    /// corner, short of the corner itself by the room a close button had
    /// there (kept: see `WindowUp`); or, the one for the prompts,
    /// under the window's bottom-left corner.
    pub(super) fn tag_params(&self, index: usize) -> Option<(&Label, TileParams)> {
        let tag = self.tags.get(index)?.as_ref()?;
        // Above where the focused window rests, whether or not it has got
        // there yet: the tags do not blink while windows change places.
        let pose = match self.active.and_then(|id| self.slot(id)) {
            Some(_) => self.active_pose(),
            // With no session open there is no window to act on, but the
            // version and an update still belong in their corner.
            None if matches!(index, VERSION_TAG | UPDATE_TAG) => self.pane_pose(0),
            None => return None,
        };
        let l = &self.layout;
        let width = |t: &Label| t.surface.width() as f32 * l.label_scale;
        // The title bar's row is the window's to drag by, so only what is
        // read and never clicked can go there: the version.
        let titled = self.top_inset > 0.0;
        if index == VERSION_TAG && titled {
            let size = Vec2::new(width(tag), tag.surface.height() as f32 * l.label_scale);
            let center = Vec2::new(
                self.viewport.0 as f32 - 10.0 * self.scale - size.x / 2.0,
                self.top_inset / 2.0,
            );
            return Some((
                tag,
                TileParams {
                    dim: VERSION_DIM,
                    ..TileParams::plain(center.round().extend(0.0), size)
                },
            ));
        }
        // Tags run leftwards from the corner, first one outermost.
        let before: f32 = TAG_ORDER
            .iter()
            .take_while(|other| **other != index)
            .filter(|other| !(titled && **other == VERSION_TAG))
            .filter_map(|other| self.tags[*other].as_ref())
            .map(|t| width(t) + 6.0 * self.scale)
            .sum();
        let size = Vec2::new(width(tag), tag.surface.height() as f32 * l.label_scale);
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let center = if index == PROMPTS_TAG {
            // Under the window as far in as its title is above it.
            Vec2::new(
                pose.x - tile.x / 2.0 + size.x / 2.0 + 6.0 * self.scale,
                pose.y + tile.y / 2.0 + l.label_gap + size.y / 2.0,
            )
        } else if index == DICTATE_TAG {
            // After the tag for the prompts, where there is one.
            let before = self.tags[PROMPTS_TAG]
                .as_ref()
                .map_or(0.0, |t| width(t) + 6.0 * self.scale);
            Vec2::new(
                pose.x - tile.x / 2.0 + before + size.x / 2.0 + 6.0 * self.scale,
                pose.y + tile.y / 2.0 + l.label_gap + size.y / 2.0,
            )
        } else if index == CHANGES_TAG {
            Vec2::new(
                self.changes_tag_middle(size.x),
                pose.y + tile.y / 2.0 + l.label_gap + size.y / 2.0,
            )
        } else {
            Vec2::new(
                pose.x + tile.x / 2.0 - size.x / 2.0 - 30.0 * self.scale - before,
                pose.y - tile.y / 2.0 - l.label_gap - size.y / 2.0,
            )
        };
        let pointed = self.hover == Hover::Tag(index);
        Some((
            tag,
            TileParams {
                radius: 4.0 * self.scale,
                dim: match (pointed, index) {
                    (_, VERSION_TAG) => VERSION_DIM,
                    (true, _) => 0.0,
                    (false, UPDATE_TAG) => 0.08,
                    (false, _) => 0.3,
                },
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    /// The usage readout, for diagnostics: the line it shows, then what
    /// is known of each machine. Nothing if nothing is known.
    pub(super) fn describe_usage(&self) -> Vec<String> {
        let readings = self.usage.readings(SystemTime::now());
        if readings.is_empty() {
            return Vec::new();
        }
        let shown = match self.usage_room() {
            None => "(not shown: no title bar)".to_owned(),
            Some((_, room)) => match self.usage_shown(&readings, room) {
                line if line.is_empty() => "(not shown: no room)".to_owned(),
                line => usage::text(&line),
            },
        };
        std::iter::once(format!("usage: {shown}"))
            .chain(
                readings
                    .iter()
                    .map(|reading| format!("usage of {}", usage::describe(reading))),
            )
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::labels::tests::read;

    #[test]
    fn the_usage_readout_is_quiet_but_for_what_is_nearly_used_up() {
        let window = |name: &str, used| usage::Gauge {
            name: name.into(),
            used,
            resets_in: None,
        };
        let readings = [
            usage::Reading {
                machine: None,
                also: Vec::new(),
                stale: false,
                windows: vec![window("five_hour", 85), window("seven_day", 97)],
            },
            usage::Reading {
                machine: Some("ミニ".into()),
                also: Vec::new(),
                stale: true,
                windows: vec![window("five_hour", 3), window("seven_day", 96)],
            },
        ];
        let line = usage::line(&readings, 80);
        let cells = usage_cells(&line);
        // Every cell in its place, within the width the texture is given:
        // a name in wide characters takes two cells a character.
        let (text, _) = read(&cells);
        assert_eq!(text, "thisMac5h85%·week97%ミニ5h3%·week96%");
        assert!(cells.iter().all(|c| usize::from(c.x) < usage::width(&line)));
        assert_eq!(usage::width(&line), 26 + 4 + 21);
        let color = |c: char| cells.iter().find(|cell| cell.text == CellText::Char(c));
        let color = |c: char| color(c).map(|cell| cell.fg).unwrap();
        // Amber from 80%, red from 95%; everything else as quiet as the
        // version, this Mac's name quieter, another machine's in blue.
        assert_eq!(color('8'), [0xf0, 0xa8, 0x4a]);
        assert_eq!(color('9'), [0xff, 0x7a, 0x5c]);
        let version = LABEL_COLOR.map(|c| (f32::from(c) * (1.0 - VERSION_DIM)).round() as u8);
        assert_eq!(color('·'), version);
        assert!(color('M') < version);
        let lit = |ink| usage_color(ink, false);
        let remote = lit(usage::Ink::Remote);
        assert!(remote[2] > remote[0] && remote[2] > version[2]);
        // A machine not heard from lately is dimmer in every colour.
        assert_eq!(color('ミ'), usage_color(usage::Ink::Remote, true));
        for ink in [
            usage::Ink::Quiet,
            usage::Ink::Here,
            usage::Ink::Remote,
            usage::Ink::High,
            usage::Ink::Full,
        ] {
            let (lit, dim) = (lit(ink), usage_color(ink, true));
            assert!(lit.iter().zip(dim).all(|(lit, dim)| dim < *lit), "{ink:?}");
        }
    }
}
