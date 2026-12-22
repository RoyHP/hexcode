//! What is laid over a session's picture, on its preview and on its
//! window, to say what the picture does not:
//!
//! - how many subagents it has running (`AgentsMark`);
//! - that its connection is down (`Unlinked`), with what is happening
//!   under the sign on its window;
//! - how it is billed, when the plan does not cover it: a band across the
//!   top of the preview, and a line above the terminal, in rows kept
//!   clear for it (see `panes`);
//! - and over the middle of its window, that typing is held back from it,
//!   with the button that lets it through.
//!
//! They are together because they share the room there is: each says less
//! as the picture gets smaller, and they keep off one another where they
//! can. (The marker of subagents shares the bottom edge of a preview with
//! the badge, and `badge` decides between the two.) The notes written
//! over a window, by these and by others, are laid out here as well
//! (`note_rows`, `note_label`).

use super::*;

/// A session past its plan's limits, on paid credits or (with those
/// switched off) on nothing: not the red of one billed per token, nor the
/// amber of one nobody is signed in to, so that the three can be told
/// apart on a preview too small for words.
const CREDITS_COLOR: [u8; 3] = [0xc0, 0x8b, 0xff];
/// The room around the words of what holds typing back from a session,
/// in points: at their sides, and above and below.
pub(super) const GUARD_NOTE_PAD: Vec2 = Vec2::new(18.0, 12.0);
/// The row of what holds typing back that is its button.
pub(super) const GUARD_BUTTON_ROW: usize = 3;
/// How many subagents a session has running, on its preview and in its
/// labels: the colour of work going on.
pub(super) const AGENTS_COLOR: [u8; 3] = [0xf0, 0xa8, 0x4a];
/// What that is written on, on a preview.
pub(super) const AGENTS_FACE: [u8; 3] = [0x12, 0x14, 0x19];
/// How large it is written there, against the terminal's own text.
pub(super) const AGENTS_MARK_SCALE: f32 = 0.8;
/// What the sign of a connection that is down is drawn on, in the offline
/// chip's colour: on a preview, on a window, and the line under it there.
pub(super) const UNLINKED_FACE: [u8; 3] = [0x12, 0x14, 0x19];
/// The room around that line on what it is written on, in points: at its
/// sides, and above and below.
pub(super) const UNLINKED_NOTE_PAD: Vec2 = Vec2::new(8.0, 5.0);
/// How large that sign is, in points: on a preview half the preview's
/// height, but no smaller and no larger than these; and on a window.
const UNLINKED_LEAST: f32 = 16.0;
const UNLINKED_MOST: f32 = 40.0;
pub(super) const UNLINKED_WINDOW: f32 = 64.0;

/// A number of running subagents, in words.
pub(super) fn agents_text(count: usize) -> String {
    match count {
        1 => "1 agent".to_owned(),
        count => format!("{count} agents"),
    }
}

/// Why a session on another machine has the sign of no connection on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unlinked {
    /// The connection it had has dropped.
    Lost,
    /// It has never been connected to, and an attempt has failed.
    Unreached,
}

/// How that sign is drawn over a session's full-size window: the sign,
/// and under it what the line that says what is happening is written on,
/// the line, and where the line goes. No line where none has been drawn.
pub(super) struct UnlinkedPane<'a> {
    pub(super) sign: TileParams,
    pub(super) note: Option<(TileParams, &'a Label, TileParams)>,
}

/// How what holds typing back from a session is drawn over its window:
/// what it is written on, the button in it, and the words with where
/// they go.
pub(super) struct GuardPane<'a> {
    pub(super) face: TileParams,
    pub(super) button: TileParams,
    pub(super) label: &'a Label,
    pub(super) words: TileParams,
}

impl Unlinked {
    /// What a session's pictures say of a connection in `state`, with or
    /// without a known `problem`. A session being connected to for the
    /// first time has lost nothing, and for the second or two that takes
    /// there is nothing to say beyond its label's "connecting"; once an
    /// attempt has failed, there is.
    fn of(state: LinkState, problem: bool) -> Option<Self> {
        match (state, problem) {
            (LinkState::Reconnecting, _) => Some(Self::Lost),
            (LinkState::Connecting, true) => Some(Self::Unreached),
            (LinkState::Connecting, false) | (LinkState::Connected, _) => None,
        }
    }

    /// The same of a session: `link` is its connection, if it has one,
    /// and whether there is a known problem with it. One that has `ended`
    /// has no connection to miss, and one that is being started again
    /// was ended on purpose.
    pub(super) fn on(
        link: Option<(LinkState, bool)>,
        ended: bool,
        restarting: bool,
    ) -> Option<Self> {
        let (state, problem) = link.filter(|_| !ended && !restarting)?;
        Self::of(state, problem)
    }

    /// What is said under the sign on a window: what is happening, and
    /// under that the reason, if one is known.
    pub(super) fn note(self, machine: &str, problem: Option<String>) -> Vec<String> {
        let doing = match self {
            Self::Lost => format!("connection to {machine} lost · reconnecting…"),
            Self::Unreached => format!("cannot connect to {machine} yet · still trying…"),
        };
        std::iter::once(doing).chain(problem).collect()
    }
}

/// Where the sign of no connection goes on a preview of `preview` pixels,
/// measured from the preview's centre, and how large it is: in the middle,
/// half the preview's height across, but never so small that it cannot be
/// read nor so large that it hides the screen behind it.
///
/// `marker` is the marker of running subagents in the preview's
/// bottom-left corner, if there is one: where its centre is from the
/// preview's, and its size. A sign that would touch it is made smaller,
/// as far as it can still be read; failing that it goes in the middle of
/// the room above the marker; and if there is no room worth having there
/// either, it stays where it was, over the marker.
pub(super) fn unlinked_place(
    preview: Vec2,
    marker: Option<(Vec2, Vec2)>,
    scale: f32,
) -> (Vec2, f32) {
    let short = preview.min_element().max(0.0);
    let least = (UNLINKED_LEAST * scale).min(short);
    let size = (short * 0.5)
        .clamp(least, (UNLINKED_MOST * scale).max(least))
        .round();
    let Some((at, extent)) = marker else {
        return (Vec2::ZERO, size);
    };
    let gap = scale;
    // The largest sign in the middle that the marker is clear of.
    let clear = ((at.abs() - extent / 2.0).max_element() - gap) * 2.0;
    if clear >= least {
        return (Vec2::ZERO, size.min(clear.floor()));
    }
    let top = -preview.y / 2.0;
    let room = at.y - extent.y / 2.0 - gap - top;
    let fitted = size.min(room * 0.76).round();
    if fitted < least * 0.6 {
        return (Vec2::ZERO, size);
    }
    (Vec2::new(0.0, (top + room / 2.0).round()), fitted)
}

/// How a preview says that its session has subagents running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AgentsMark {
    /// Their number on a small dark pill, in words (`2 agents`) or, on a
    /// preview with no room for that, alone.
    Count(String),
    /// A preview too small for any number: a dot.
    Dot,
    /// Too small even for that, or nothing to say.
    None,
}

impl AgentsMark {
    /// The fullest form there is room for on a preview of `preview`
    /// pixels, where a cell of the pill's text takes `cell` pixels. The
    /// marker sits in the bottom-left corner. It never takes more than the
    /// lower half of the preview, nor comes closer to its sides than the
    /// margin it keeps from its corner, nor reaches into the square of
    /// `button` pixels in the top-right corner, which is the close
    /// button's at its largest. (The button under or beside that one is
    /// outside the square, and is kept to the preview's top half like it:
    /// see `popout::preview_buttons`.)
    ///
    /// In a crowded stack only the bottom of a preview shows, `showing`
    /// pixels of it, under the label of the preview above: the marker
    /// stays within that, a little clear of the label.
    pub(super) fn fitting(
        count: usize,
        preview: Vec2,
        showing: f32,
        cell: Vec2,
        button: f32,
        scale: f32,
    ) -> Self {
        if count == 0 {
            return Self::None;
        }
        let margin = Self::margin(preview, scale);
        let fits = |size: Vec2| {
            let clear =
                preview.y - margin - size.y >= button || margin + size.x <= preview.x - button;
            let shows = size.y + 2.0 * Self::pad(preview, scale) <= showing;
            size.x <= preview.x - 2.0 * margin && size.y <= preview.y * 0.5 && shows && clear
        };
        let words = format!(" {} ", agents_text(count));
        let number = format!(" {count} ");
        for text in [words, number] {
            if fits(Vec2::new(text.chars().count() as f32 * cell.x, cell.y)) {
                return Self::Count(text);
            }
        }
        let dot = Self::dot(preview, showing, scale);
        if dot >= 4.0 * scale && fits(Vec2::splat(dot)) {
            Self::Dot
        } else {
            Self::None
        }
    }

    /// How far inside the preview's corner the marker sits.
    pub(super) fn margin(preview: Vec2, scale: f32) -> f32 {
        (5.0 * scale).min(preview.y * 0.12).round()
    }

    /// The least it keeps clear of what lies over the rest of its preview.
    pub(super) fn pad(preview: Vec2, scale: f32) -> f32 {
        Self::margin(preview, scale).min(2.0 * scale)
    }

    /// How large the dot is: smaller where less of the preview shows.
    pub(super) fn dot(preview: Vec2, showing: f32, scale: f32) -> f32 {
        let usual = (preview.y * 0.3).clamp(5.0 * scale, 8.0 * scale);
        let room = showing - 2.0 * Self::pad(preview, scale);
        usual.min(room).round()
    }

    /// Where the centre of a marker of `size` pixels is, to the right of
    /// and up from its preview's bottom-left corner: in by the margin, or
    /// where too little of the preview shows for that, halfway up what
    /// does.
    pub(super) fn offset(preview: Vec2, showing: f32, size: Vec2, scale: f32) -> Vec2 {
        let margin = Self::margin(preview, scale);
        let rise = margin.min(((showing - size.y) / 2.0).floor()).max(0.0);
        Vec2::new(margin + size.x / 2.0, rise + size.y / 2.0)
    }
}

/// Draw the count of a session's running subagents, as it goes on its
/// preview, into a texture of its own.
pub(super) fn agents_mark_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    text: String,
    grid: Grid,
) -> Label {
    let cells = text
        .chars()
        .enumerate()
        .map(|(x, c)| Cell {
            x: x as u16,
            text: match c {
                ' ' => CellText::None,
                c => CellText::Char(c),
            },
            fg: AGENTS_COLOR,
            bg: Some(AGENTS_FACE),
            flags: cell_flags::BOLD,
            underline: UnderlineStyle::None,
            underline_color: AGENTS_COLOR,
        })
        .collect();
    let mut surface = term.create_surface(gpu, grid, true);
    let frame = Frame {
        rows: 1,
        full: true,
        changed: vec![(0, cells)],
        bg: BACKGROUND,
        cursor: None,
        composing: None,
    };
    term.draw(gpu, encoder, &mut surface, frame);
    let tile = scene.create_tile(gpu, &surface.view);
    Label {
        text: LabelKey::Tag(text),
        surface,
        tile,
    }
}

/// How a line of a note over a window is written: in what colour, and
/// whether in bold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NoteStyle {
    color: [u8; 3],
    bold: bool,
}

impl NoteStyle {
    pub(super) fn plain(color: [u8; 3]) -> Self {
        Self { color, bold: false }
    }

    pub(super) fn bold(color: [u8; 3]) -> Self {
        Self { color, bold: true }
    }
}

/// The cells of the lines under the sign of no connection on a window:
/// the first in the sign's colour.
pub(super) fn unlinked_note_rows(lines: &[String], cols: usize) -> Vec<Vec<Cell>> {
    let styled: Vec<(&str, NoteStyle)> = lines
        .iter()
        .enumerate()
        .map(|(y, line)| {
            let style = if y == 0 {
                NoteStyle::bold(CHIP_OFFLINE)
            } else {
                NoteStyle::plain(LABEL_COLOR)
            };
            (line.as_str(), style)
        })
        .collect();
    note_rows(&styled, cols)
}

/// The colour a session's billing is marked in, on its preview and above
/// its terminal: one for each of what is billed per token (or seems to
/// be), what is past its plan's limits, and nobody being signed in, which
/// costs nothing and is to be put right.
pub(super) fn billing_color(billed: Billed) -> [u8; 3] {
    match billed {
        Billed::SignedOut => CHIP_OFFLINE,
        Billed::Credits => CREDITS_COLOR,
        Billed::Plan | Billed::Key | Billed::Cloud | Billed::Unsure => PAID_COLOR,
    }
}

/// How many cells across some words take: as many as their longest line.
pub(super) fn lines_cells(words: &str) -> usize {
    words
        .lines()
        .map(crate::session::text_cells)
        .max()
        .unwrap_or(0)
}

/// The form of some words to use where there are `cols` cells for them:
/// the first that fits, of forms given the fullest first. Failing all of
/// them the last, which is then cut short.
pub(super) fn fitting_form<S: AsRef<str>>(forms: &[S], cols: usize) -> Option<&str> {
    forms
        .iter()
        .map(AsRef::as_ref)
        .find(|form| lines_cells(form) <= cols)
        .or(forms.last().map(AsRef::as_ref))
}

/// The lines of what holds typing back from a session, over the middle of
/// its window: that it is held back and why, the words on the button that
/// lets it through (on row [`GUARD_BUTTON_ROW`], with a row clear above
/// and below for the button they are written on), and where to turn the
/// check off.
///
/// `cols` is how many cells across there are for them: why typing is held
/// back, and where the check is turned off, are said in fewer words where
/// the full ones do not fit.
pub(super) fn guard_lines(cols: usize) -> [(&'static str, NoteStyle); 6] {
    let why = fitting_form(&billing::HELD_WHY, cols).unwrap_or("");
    let foot = fitting_form(&billing::HELD_FOOT, cols).unwrap_or("");
    [
        (billing::HELD_TITLE, NoteStyle::bold(PAID_COLOR)),
        (why, NoteStyle::plain(LABEL_COLOR)),
        ("", NoteStyle::plain(LABEL_COLOR)),
        (billing::HELD_BUTTON, NoteStyle::bold(CHIP_TEXT)),
        ("", NoteStyle::plain(LABEL_COLOR)),
        (foot, NoteStyle::plain(TITLE_COLOR)),
    ]
}

/// The words across the top of a preview that say how its session is
/// billed, where the band they are written on is `cols` cells wide: the
/// fullest of `forms` that fits with a cell to spare at each end, or none
/// if none does (the band's colour then says it alone).
pub(super) fn billing_mark_words<'a>(forms: &[&'a str], cols: usize) -> &'a str {
    forms
        .iter()
        .find(|form| form.chars().count() + 2 <= cols)
        .copied()
        .unwrap_or("")
}

/// The cells of that band: `cols` wide and in `color`, all of it, with
/// `words` in the middle.
pub(super) fn billing_mark_cells(words: &str, cols: usize, color: [u8; 3]) -> Vec<Cell> {
    let start = cols.saturating_sub(words.chars().count()) / 2;
    let mut letters = words.chars();
    (0..cols)
        .map(|x| Cell {
            x: x as u16,
            text: match (x >= start).then(|| letters.next()).flatten() {
                Some(c) if c != ' ' => CellText::Char(c),
                _ => CellText::None,
            },
            fg: CHIP_TEXT,
            bg: Some(color),
            flags: cell_flags::BOLD,
            underline: UnderlineStyle::None,
            underline_color: CHIP_TEXT,
        })
        .collect()
}

/// The cells of the lines of a note over a window, `cols` wide, with
/// nothing behind them: each line in the middle of its row, cut short if
/// it is longer than the row.
pub(super) fn note_rows(lines: &[(&str, NoteStyle)], cols: usize) -> Vec<Vec<Cell>> {
    use crate::session::{char_cells, text_cells};
    lines
        .iter()
        .map(|(line, style)| {
            // As much of it as there is room for, with a cell kept for
            // the ellipsis if that is not all of it. Each character with
            // where it starts, in cells, and how many it takes.
            let fits = text_cells(line) <= cols;
            let room = cols.saturating_sub(usize::from(!fits));
            let mut used = 0;
            let mut kept = Vec::new();
            for c in line.chars() {
                let width = usize::from(char_cells(c));
                if used + width > room {
                    break;
                }
                kept.push((used, c, width));
                used += width;
            }
            if !fits && cols > 0 {
                kept.push((used, '…', 1));
                used += 1;
            }
            let start = (cols - used) / 2;
            let color = style.color;
            let flags = if style.bold { cell_flags::BOLD } else { 0 };
            kept.into_iter()
                .filter(|(_, c, _)| *c != ' ')
                .map(|(x, c, width)| Cell {
                    x: (start + x) as u16,
                    text: CellText::Char(c),
                    fg: color,
                    bg: None,
                    flags: if width == 2 {
                        flags | cell_flags::WIDE
                    } else {
                        flags
                    },
                    underline: UnderlineStyle::None,
                    underline_color: color,
                })
                .collect()
        })
        .collect()
}

/// Draw the lines of a note into a texture of their own: `rows` are their
/// cells, and `key` says what they were drawn from.
pub(super) fn note_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    rows: Vec<Vec<Cell>>,
    key: String,
    grid: Grid,
) -> Label {
    let changed = rows
        .into_iter()
        .take(usize::from(grid.rows))
        .enumerate()
        .map(|(y, cells)| (y as u16, cells))
        .collect();
    let mut surface = term.create_surface(gpu, grid, true);
    let frame = Frame {
        rows: grid.rows,
        full: true,
        changed,
        bg: BACKGROUND,
        cursor: None,
        composing: None,
    };
    term.draw(gpu, encoder, &mut surface, frame);
    let tile = scene.create_tile(gpu, &surface.view);
    Label {
        text: LabelKey::Tag(key),
        surface,
        tile,
    }
}

impl Workspace {
    /// The marker on a session's preview while it has subagents running,
    /// for a preview the size the stack's are (or are about to be): as it
    /// was settled, with the badge in the other corner, when the labels
    /// were last seen to.
    fn agents_mark(&self, slot: &Slot) -> AgentsMark {
        slot.badge.row().agents.clone()
    }

    /// How much of a session's preview shows, measured up from its bottom
    /// edge: all of it, since previews in the stack never lie over one
    /// another.
    pub(super) fn preview_showing(&self, _id: SessionId) -> f32 {
        self.layout.tile.1 * self.layout.stack_scale
    }

    /// How far into a preview, from its top-right corner, its close button
    /// reaches at its largest, with the gap it keeps from the edges: the
    /// side of the square that the marker of subagents keeps out of. (The
    /// button that takes the session out is under it or beside it, past
    /// that square and never past the middle of the preview: where and
    /// how large they all are is `popout::preview_buttons`.)
    pub(super) fn close_reach(&self) -> f32 {
        2.0 * self.badge_radius() + 3.0 * self.scale
    }

    /// Where that marker goes: inside the preview's bottom-left corner,
    /// or beside the name of the machine where that is there. The close
    /// button is at the top right, and the bar of a session on screen is
    /// outside the left edge.
    pub(super) fn agents_mark_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(&'a TileGpu, TileParams)> {
        let l = &self.layout;
        let s = self.scale;
        // A preview on its way to a smaller size takes its marker down
        // with it, so that it is never larger than fits.
        let shrink = (pose.scale / l.stack_scale.max(0.001)).min(1.0);
        let tile = Vec2::new(l.tile.0, l.tile.1);
        let settled = tile * l.stack_scale;
        let showing = self.preview_showing(slot.session.id);
        let corner = Vec2::new(pose.x, pose.y) + tile * pose.scale * Vec2::new(-0.5, 0.5);
        // (Beside the name of the machine, where that is in the corner.)
        let lead = self.marker_lead(slot);
        // Its size in a settled preview, to where and how large it is now.
        let place = |size: Vec2| {
            let offset = AgentsMark::offset(settled, showing, size, s);
            let offset = (offset + Vec2::new(lead, 0.0)) * shrink;
            let centre = corner + offset * Vec2::new(1.0, -1.0);
            TileParams::plain(centre.round().extend(pose.z), size * shrink)
        };
        let color = AGENTS_COLOR.map(|c| f32::from(c) / 255.0);
        match self.agents_mark(slot) {
            AgentsMark::Count(text) => {
                let label = slot.agents_mark.as_ref().filter(|l| l.text == text)?;
                let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
                    * AGENTS_MARK_SCALE;
                Some((
                    &label.tile,
                    TileParams {
                        radius: size.y * shrink / 2.0,
                        border_color: [color[0], color[1], color[2], 0.7],
                        border_width: s.max(1.0),
                        dim: self.preview_dim(slot, pose),
                        ..place(size)
                    },
                ))
            }
            AgentsMark::Dot => {
                let size = Vec2::splat(AgentsMark::dot(settled, showing, s));
                let face = AGENTS_FACE.map(|c| f32::from(c) / 255.0);
                Some((
                    &slot.agents_dot,
                    TileParams {
                        radius: size.y * shrink / 2.0,
                        border_color: [face[0], face[1], face[2], 1.0],
                        border_width: s.max(1.0),
                        icon: Icon::Blank,
                        fill: [color[0], color[1], color[2], 1.0],
                        dim: self.preview_dim(slot, pose),
                        ..place(size)
                    },
                ))
            }
            AgentsMark::None => None,
        }
    }

    /// The sign of no connection, `size` pixels across, with its centre
    /// at `center`: on a dark face with rounded corners, so that it can be
    /// read over whatever is on the screen behind it.
    fn unlinked_params(&self, center: Vec3, size: f32) -> TileParams {
        let [r, g, b] = CHIP_OFFLINE.map(|c| f32::from(c) / 255.0);
        let face = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        TileParams {
            radius: (size * 0.28).round(),
            border_color: [r, g, b, 0.55],
            border_width: (size * 0.04).round().max(self.scale.max(1.0)),
            glow_radius: 8.0 * self.scale,
            shadow: 0.8,
            accent_color: [r, g, b],
            icon: Icon::Unlinked,
            fill: [face[0], face[1], face[2], 1.0],
            ..TileParams::plain(center, Vec2::splat(size))
        }
    }

    /// The sign on a session's preview while its connection is down, for
    /// a preview at `pose`: in the middle of it, clear of the marker of
    /// running subagents if it has one.
    pub(super) fn unlinked_mark_params(&self, slot: &Slot, pose: Pose) -> Option<TileParams> {
        slot.unlinked()?;
        let l = &self.layout;
        let preview = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let at = Vec2::new(pose.x, pose.y);
        let marker = self
            .agents_mark_params(slot, pose)
            .map(|(_, marker)| (marker.center.truncate() - at, marker.size));
        let (offset, size) = unlinked_place(preview, marker, self.scale);
        // (A preview of no size has no sign: there is nothing to draw it
        // on, and a shape of no size cannot be worked out.)
        (size >= 1.0).then(|| self.unlinked_params((at + offset).round().extend(pose.z), size))
    }

    /// The sign on a session's full-size window while its connection is
    /// down, and the line under it that says what is happening, with what
    /// that line is written on: together in the middle of the window.
    /// They travel with the window, and fade as it shrinks back to its
    /// preview, which has a sign of its own.
    pub(super) fn unlinked_pane_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<UnlinkedPane<'a>> {
        slot.unlinked()?;
        let l = &self.layout;
        let s = self.scale;
        let span = (1.0 - l.stack_scale).max(0.001);
        let t = ((pose.scale - l.stack_scale) / span).clamp(0.0, 1.0);
        let opacity = t * t * t;
        if opacity < 0.01 {
            return None;
        }
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let size = (UNLINKED_WINDOW * s * pose.scale)
            .min(tile.min_element() * 0.4)
            .round();
        if size < 1.0 {
            return None;
        }
        let gap = (10.0 * s * pose.scale).round();
        let pad = (UNLINKED_NOTE_PAD * s * pose.scale).round();
        // The line, where there is one and the window has room for it
        // under the sign: a window too narrow or too low has the sign
        // alone, and the label above it still says the rest.
        let note = slot
            .unlinked_note
            .as_ref()
            .map(|label| {
                let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
                    * l.label_scale
                    * pose.scale;
                let rows = f32::from(label.surface.grid().rows.max(1));
                (label, extent, extent.y / rows)
            })
            .filter(|&(_, extent, _)| {
                extent.x + 2.0 * pad.x <= tile.x - 2.0 * pad.x
                    && size + gap + extent.y + 2.0 * pad.y <= tile.y - 2.0 * pad.y
            });
        // Sign and first line together are in the middle of the window:
        // the reason, which comes a moment later as a second line, goes
        // under them and moves nothing.
        let centred = size + note.map_or(0.0, |(_, _, row)| gap + row + 2.0 * pad.y);
        let whole = size + note.map_or(0.0, |(_, note, _)| gap + note.y + 2.0 * pad.y);
        let top = pose.y - centred / 2.0;
        let note = note.map(|(label, extent, _)| (label, extent));
        let sign = TileParams {
            opacity,
            ..self.unlinked_params(
                Vec2::new(pose.x, top + size / 2.0).round().extend(pose.z),
                size,
            )
        };
        let [r, g, b] = CHIP_OFFLINE.map(|c| f32::from(c) / 255.0);
        let face = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        let note = note.map(|(label, extent)| {
            let center = Vec2::new(pose.x, top + whole - pad.y - extent.y / 2.0)
                .round()
                .extend(pose.z);
            let under = TileParams {
                radius: (7.0 * s * pose.scale).round(),
                border_color: [r, g, b, 0.4],
                border_width: s.max(1.0),
                glow_radius: 8.0 * s,
                shadow: 0.8,
                icon: Icon::Blank,
                fill: [face[0], face[1], face[2], 1.0],
                opacity,
                ..TileParams::plain(center, extent + 2.0 * pad)
            };
            let words = TileParams {
                opacity,
                ..TileParams::plain(center, extent)
            };
            (under, label, words)
        });
        Some(UnlinkedPane { sign, note })
    }

    /// How strongly what lies over a session's window shows, for a window
    /// at `pose`: it fades as the window shrinks back to its preview,
    /// which says the same in its own way.
    fn pane_fade(&self, pose: Pose) -> Option<f32> {
        let l = &self.layout;
        let span = (1.0 - l.stack_scale).max(0.001);
        let t = ((pose.scale - l.stack_scale) / span).clamp(0.0, 1.0);
        let opacity = t * t * t;
        (opacity >= 0.01).then_some(opacity)
    }

    /// The band across the top of a session's preview that says how it is
    /// billed, for a preview at `pose`: just inside the preview's top
    /// edge, and smaller with a preview on its way to a smaller size.
    pub(super) fn billing_mark_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(&'a Label, TileParams)> {
        let label = slot.billing_mark.as_ref()?;
        slot.billed().filter(|billed| !billed.mark().is_empty())?;
        let l = &self.layout;
        let shrink = (pose.scale / l.stack_scale.max(0.001)).min(1.0);
        let tile = Vec2::new(l.tile.0, l.tile.1);
        let margin = AgentsMark::margin(tile * l.stack_scale, self.scale);
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * AGENTS_MARK_SCALE
            * shrink;
        let top = pose.y - tile.y * pose.scale / 2.0;
        let centre = Vec2::new(pose.x, top + margin * shrink + size.y / 2.0);
        Some((
            label,
            TileParams {
                radius: (3.0 * self.scale * shrink).round(),
                dim: pose.dim,
                ..TileParams::plain(centre.round().extend(pose.z), size)
            },
        ))
    }

    /// How many cells across there are for what is said above a session's
    /// terminal about how it is billed: what a window has for its label
    /// when it does not share the strip above it with the tags, less a
    /// little.
    pub(super) fn billing_note_cols(&self) -> usize {
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let room = self.layout.tile.0 - 48.0 * self.scale;
        ((room / cell.max(1.0)).floor().clamp(4.0, 200.0) as usize).saturating_sub(4)
    }

    /// What is said above a session's terminal about how it is billed, in
    /// the fullest words this window has room for. None within the plan,
    /// or in a window with no room for a few words.
    pub(super) fn billing_words(&self, slot: &Slot) -> Option<String> {
        let most = self.billing_note_cols();
        let forms = slot.billing_note();
        fitting_form(&forms, most)
            .filter(|_| most >= 8)
            .map(str::to_owned)
    }

    /// The line above a session's terminal while the plan does not cover
    /// it, or nobody is signed in: what it is written on, the words, and
    /// where the words go. It is in the rows of the window kept clear for
    /// it (see `slot_grid`), from one side of the window to the other, and
    /// travels and fades with the window. None until those rows are there.
    pub(super) fn billing_pane_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(TileParams, &'a Label, TileParams)> {
        let label = slot.billing_note.as_ref()?;
        let billed = slot.billed().filter(|billed| !billed.mark().is_empty())?;
        let opacity = self.pane_fade(pose)?;
        let l = &self.layout;
        let grid = slot.surface.grid();
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * l.label_scale
            * pose.scale;
        // Half the terminal's border above it and at its sides, and the
        // other half between it and the first row.
        let inset = (grid.pad as f32 / 2.0 * pose.scale).round();
        let band = Vec2::new(tile.x - 2.0 * inset, grid.top as f32 * pose.scale);
        if extent.x > band.x || extent.y > band.y {
            return None;
        }
        let center = Vec2::new(pose.x, pose.y - tile.y / 2.0 + inset + band.y / 2.0)
            .round()
            .extend(pose.z);
        let [r, g, b] = billing_color(billed).map(|c| f32::from(c) / 255.0);
        let under = TileParams {
            radius: (5.0 * self.scale * pose.scale).round(),
            icon: Icon::Blank,
            fill: [r, g, b, 1.0],
            opacity,
            ..TileParams::plain(center, band)
        };
        let words = TileParams {
            opacity,
            ..TileParams::plain(center, extent)
        };
        Some((under, label, words))
    }

    /// What holds typing back from a session, over the middle of its
    /// window: a dark face edged in the colour of cost, with the words on
    /// it and the button that lets typing through. Its edge stands out
    /// for a moment after something typed was held back, so that it is
    /// plain why nothing happened. None while the sign of no connection
    /// is there instead (nothing is sent to a session out of reach
    /// anyway), or the window has no room for it.
    pub(super) fn guard_pane_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<GuardPane<'a>> {
        if !slot.guarded(self.options.config.billing_guard) || slot.unlinked().is_some() {
            return None;
        }
        let label = slot.guard_note.as_ref()?;
        let opacity = self.pane_fade(pose)?;
        let l = &self.layout;
        let s = self.scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * l.label_scale
            * pose.scale;
        let pad = (GUARD_NOTE_PAD * s * pose.scale).round();
        let size = extent + 2.0 * pad;
        if size.x > tile.x - 2.0 * pad.x || size.y > tile.y - 2.0 * pad.y {
            return None;
        }
        let center = Vec2::new(pose.x, pose.y).round();
        let stress = slot.guard.stress(Instant::now());
        let [r, g, b] = PAID_COLOR.map(|c| f32::from(c) / 255.0);
        let dark = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        let face = TileParams {
            radius: (10.0 * s * pose.scale).round(),
            border_color: [r, g, b, 0.6 + 0.4 * stress],
            border_width: (s * (1.5 + 2.5 * stress)).round().max(1.0),
            glow_color: [r, g, b, 0.9 * stress],
            glow_radius: 16.0 * s,
            shadow: 0.8,
            icon: Icon::Blank,
            fill: [dark[0], dark[1], dark[2], 1.0],
            opacity,
            ..TileParams::plain(center.extend(pose.z), size)
        };
        // The button is behind the words of its row, which is as wide as
        // the widest line: so many cells in the middle of that, with room
        // around them.
        let grid = label.surface.grid();
        let row = extent.y / f32::from(grid.rows.max(1));
        let cell = extent.x / f32::from(grid.cols.max(1));
        let cells = crate::session::text_cells(billing::HELD_BUTTON).min(usize::from(grid.cols));
        let pointed = self.hover == Hover::GuardButton(slot.session.id);
        let lift = if pointed { 0.12 } else { 0.0 };
        let button = TileParams {
            radius: (6.0 * s * pose.scale).round(),
            icon: Icon::Blank,
            fill: [r + lift, g + lift, b + lift, 1.0],
            opacity,
            ..TileParams::plain(
                Vec2::new(
                    center.x,
                    center.y - extent.y / 2.0 + row * (GUARD_BUTTON_ROW as f32 + 0.5),
                )
                .round()
                .extend(pose.z),
                Vec2::new(cells as f32 * cell + 3.0 * cell, row * 1.9).round(),
            )
        };
        let words = TileParams {
            opacity,
            ..TileParams::plain(center.extend(pose.z), extent)
        };
        Some(GuardPane {
            face,
            button,
            label,
            words,
        })
    }

    /// The user has said to go on typing into a session billed per token.
    /// Returns whether typing was being held back from it.
    pub(super) fn accept_guard(&mut self, id: SessionId) -> bool {
        let on = self.options.config.billing_guard;
        let accepted = self.slot_mut(id).is_some_and(|slot| {
            let billed = slot.billed();
            slot.guard.accept(billed, on)
        });
        // What arrived while typing was held back is typed now.
        if accepted {
            self.type_arrived(id);
        }
        accepted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of the cells of one row, blanks where there is no cell.
    fn row_text(row: &[Cell], cols: usize) -> String {
        (0..cols)
            .map(|x| match row.iter().find(|c| usize::from(c.x) == x) {
                Some(Cell {
                    text: CellText::Char(c),
                    ..
                }) => *c,
                _ => ' ',
            })
            .collect()
    }

    #[test]
    fn each_way_of_being_off_the_plan_has_a_colour_of_its_own() {
        assert_eq!(billing_color(Billed::Key), PAID_COLOR);
        assert_eq!(billing_color(Billed::Cloud), PAID_COLOR);
        assert_eq!(billing_color(Billed::Unsure), PAID_COLOR);
        assert_eq!(billing_color(Billed::Credits), CREDITS_COLOR);
        assert_eq!(billing_color(Billed::SignedOut), CHIP_OFFLINE);
        // Told apart where there is no room for a word.
        let colors = [PAID_COLOR, CREDITS_COLOR, CHIP_OFFLINE];
        for (i, color) in colors.iter().enumerate() {
            assert!(colors[i + 1..].iter().all(|other| other != color));
        }
    }

    #[test]
    fn the_band_on_a_preview_says_as_much_as_it_has_room_for() {
        let forms = Billed::Key.mark();
        assert_eq!(billing_mark_words(forms, 23), "billed per token");
        assert_eq!(billing_mark_words(forms, 18), "billed per token");
        assert_eq!(billing_mark_words(forms, 17), "per token");
        assert_eq!(billing_mark_words(forms, 11), "per token");
        assert_eq!(billing_mark_words(forms, 10), "API");
        assert_eq!(billing_mark_words(forms, 5), "API");
        // No room for a word: the band's colour says it alone.
        assert_eq!(billing_mark_words(forms, 4), "");
        assert_eq!(billing_mark_words(Billed::SignedOut.mark(), 12), "no login");
        // The band is filled from end to end, with the words in its middle.
        let cells = billing_mark_cells("per token", 13, PAID_COLOR);
        assert_eq!(cells.len(), 13);
        assert!(cells.iter().all(|c| c.bg == Some(PAID_COLOR)));
        assert!(cells.iter().enumerate().all(|(x, c)| usize::from(c.x) == x));
        assert_eq!(row_text(&cells, 13), "  per token  ");
        let bare = billing_mark_cells("", 3, CHIP_OFFLINE);
        assert_eq!(row_text(&bare, 3), "   ");
        assert!(bare.iter().all(|c| c.bg == Some(CHIP_OFFLINE)));
        assert!(billing_mark_cells("", 0, PAID_COLOR).is_empty());
        // (Words longer than the band, which are never chosen, are cut.)
        assert_eq!(
            row_text(&billing_mark_cells("per token", 4, PAID_COLOR), 4),
            "per "
        );
    }

    #[test]
    fn what_is_said_across_a_window_is_the_fullest_form_that_fits() {
        let forms = Billed::Credits.banner(None);
        // On one line where there is room, on two where there is not, and
        // then in fewer words.
        let one = fitting_form(&forms, 140).unwrap();
        assert_eq!(one.lines().count(), 1);
        assert!(one.ends_with("until the limits reset."));
        let two = fitting_form(&forms, 100).unwrap();
        assert_eq!(two.lines().count(), 2);
        assert_eq!(lines_cells(two), 78);
        let short = fitting_form(&forms, 60).unwrap();
        assert!(short.ends_with("With credits off, no answers until the limits reset."));
        assert_eq!(
            fitting_form(&forms, 45),
            Some("On paid credits: past your plan's limits")
        );
        // Too narrow for any of them: the shortest, to be cut.
        assert_eq!(fitting_form(&forms, 3), Some("On paid credits"));
        assert_eq!(fitting_form::<String>(&[], 80), None);
    }

    #[test]
    fn what_holds_typing_back_has_its_button_on_a_row_of_its_own() {
        let lines = guard_lines(80);
        assert_eq!(lines[0].0, "Typing is held back");
        assert_eq!(lines[1].0, billing::HELD_WHY[0]);
        assert_eq!(lines[GUARD_BUTTON_ROW].0, billing::HELD_BUTTON);
        // Clear above and below, for the button the words are written on.
        assert_eq!(lines[GUARD_BUTTON_ROW - 1].0, "");
        assert_eq!(lines[GUARD_BUTTON_ROW + 1].0, "");
        // It says where the check is turned off.
        assert!(lines[5].0.contains("Settings"));
        // In a narrow window, why is said in fewer words.
        assert_eq!(guard_lines(40)[1].0, billing::HELD_WHY[1]);
        let cols = 40;
        let rows = note_rows(&guard_lines(cols), cols);
        assert_eq!(rows.len(), 6);
        assert_eq!(row_text(&rows[1], cols).trim(), billing::HELD_WHY[1]);
        assert_eq!(
            row_text(&rows[GUARD_BUTTON_ROW], cols).trim(),
            billing::HELD_BUTTON
        );
        assert!(rows[2].is_empty() && rows[4].is_empty());
        // Dark words in bold, to be read on the button's colour.
        assert!(
            rows[GUARD_BUTTON_ROW]
                .iter()
                .all(|c| c.fg == CHIP_TEXT && c.flags & cell_flags::BOLD != 0 && c.bg.is_none())
        );
    }

    #[test]
    fn the_marker_on_a_preview_shrinks_with_it_and_stays_inside() {
        let cell = Vec2::new(16.0, 34.0) * AGENTS_MARK_SCALE;
        let (scale, button) = (2.0, 50.0);
        let mark = |count: usize, preview: Vec2| {
            AgentsMark::fitting(count, preview, preview.y, cell, button, scale)
        };
        // A preview at its full size says it in words.
        let full = Vec2::new(280.0, 190.0);
        assert_eq!(mark(2, full), AgentsMark::Count(" 2 agents ".into()));
        assert_eq!(mark(1, full), AgentsMark::Count(" 1 agent ".into()));
        assert_eq!(mark(0, full), AgentsMark::None);
        // Smaller ones give the number alone, then a dot, then nothing.
        assert_eq!(mark(2, full * 0.46), AgentsMark::Count(" 2 ".into()));
        assert_eq!(mark(2, full * 0.3), AgentsMark::Dot);
        assert_eq!(mark(2, full * 0.1), AgentsMark::None);
        // More of them than fit in words are still counted.
        assert_eq!(
            mark(64, Vec2::new(140.0, 95.0)),
            AgentsMark::Count(" 64 ".into())
        );

        // At every size the marker is inside its preview, in the lower
        // half, and clear of the square in the corner that is the close
        // button's at its largest.
        let mut forms = Vec::new();
        for step in 1..=200 {
            let preview = full * (step as f32 / 200.0);
            let form = mark(12, preview);
            let size = match &form {
                AgentsMark::Count(text) => Vec2::new(text.chars().count() as f32 * cell.x, cell.y),
                AgentsMark::Dot => Vec2::splat(AgentsMark::dot(preview, preview.y, scale)),
                AgentsMark::None => Vec2::ZERO,
            };
            if form != AgentsMark::None {
                let margin = AgentsMark::margin(preview, scale);
                assert!(margin > 0.0 && size.x > 0.0);
                assert!(size.x + 2.0 * margin <= preview.x, "{preview}: {form:?}");
                assert!(size.y <= preview.y / 2.0, "{preview}: {form:?}");
                let below = preview.y - margin - size.y >= button;
                let beside = margin + size.x <= preview.x - button;
                assert!(below || beside, "{preview}: {form:?}");
            }
            if forms.last() != Some(&form) {
                forms.push(form);
            }
        }
        // Growing, it only ever says more.
        assert_eq!(
            forms,
            [
                AgentsMark::None,
                AgentsMark::Dot,
                AgentsMark::Count(" 12 ".into()),
                AgentsMark::Count(" 12 agents ".into()),
            ]
        );

        // Under another preview, with only its bottom showing, the marker
        // keeps to the part that shows, clear of the label lying over the
        // rest: smaller, and gone before it would be written over.
        let covered = |showing: f32| AgentsMark::fitting(2, full, showing, cell, button, scale);
        let pill = cell.y + 2.0 * AgentsMark::pad(full, scale);
        assert_eq!(covered(pill), AgentsMark::Count(" 2 agents ".into()));
        assert_eq!(covered(pill - 1.0), AgentsMark::Dot);
        assert_eq!(AgentsMark::dot(full, pill - 1.0, scale), 16.0);
        assert_eq!(covered(20.0), AgentsMark::Dot);
        assert_eq!(AgentsMark::dot(full, 20.0, scale), 12.0);
        assert_eq!(covered(15.0), AgentsMark::None);
        assert_eq!(covered(0.0), AgentsMark::None);
        // Whatever shows, it lies wholly within it.
        for showing in 1..=190 {
            let showing = showing as f32;
            let size = match covered(showing) {
                AgentsMark::Count(text) => Vec2::new(text.chars().count() as f32 * cell.x, cell.y),
                AgentsMark::Dot => Vec2::splat(AgentsMark::dot(full, showing, scale)),
                AgentsMark::None => continue,
            };
            let centre = AgentsMark::offset(full, showing, size, scale);
            let (bottom, top) = (centre.y - size.y / 2.0, centre.y + size.y / 2.0);
            assert!(bottom >= 2.0 && top <= showing - 2.0, "{showing}: {size}");
            assert!(bottom <= AgentsMark::margin(full, scale));
        }
    }

    #[test]
    fn a_connection_that_is_down_is_marked_and_one_being_made_is_not() {
        use LinkState::{Connected, Connecting, Reconnecting};
        // Up, or being made for the first time: nothing to mark.
        assert_eq!(Unlinked::of(Connected, false), None);
        assert_eq!(Unlinked::of(Connected, true), None);
        assert_eq!(Unlinked::of(Connecting, false), None);
        // A first attempt that failed; and a connection that dropped,
        // whether or not it is known why yet.
        assert_eq!(Unlinked::of(Connecting, true), Some(Unlinked::Unreached));
        assert_eq!(Unlinked::of(Reconnecting, false), Some(Unlinked::Lost));
        assert_eq!(Unlinked::of(Reconnecting, true), Some(Unlinked::Lost));

        // What is said on the window: what is happening, then why.
        assert_eq!(
            Unlinked::Lost.note("mini", None),
            ["connection to mini lost · reconnecting…"]
        );
        assert_eq!(
            Unlinked::Unreached.note("mini", Some("no answer".into())),
            ["cannot connect to mini yet · still trying…", "no answer"]
        );

        // Each line is in the middle of its row, as it was said.
        let lines = Unlinked::Lost.note("mini", Some("No answer: is it awake?".into()));
        let rows = unlinked_note_rows(&lines, 41);
        let text = |row: &[Cell]| {
            let mut line = vec![' '; 41];
            for cell in row {
                if let CellText::Char(c) = cell.text {
                    assert_eq!(line[usize::from(cell.x)], ' ', "two cells in one place");
                    line[usize::from(cell.x)] = c;
                }
            }
            line.into_iter().collect::<String>()
        };
        assert_eq!(text(&rows[0]), " connection to mini lost · reconnecting… ");
        assert_eq!(text(&rows[1]), "         No answer: is it awake?         ");
        assert!(
            rows[0]
                .iter()
                .all(|c| c.fg == CHIP_OFFLINE && c.bg.is_none())
        );
        assert!(rows[1].iter().all(|c| c.fg == LABEL_COLOR));
        // One too long for the row is cut short, and says that it is.
        let rows = unlinked_note_rows(&lines, 12);
        let cut: Vec<String> = rows.iter().map(|row| text(row)).collect();
        assert_eq!(cut[0].trim_end(), "connection …");
        assert_eq!(cut[1].trim_end(), "No answer: …");
        // No room at all is no reason to fall over.
        assert!(unlinked_note_rows(&lines, 0).iter().all(Vec::is_empty));
        assert_eq!(unlinked_note_rows(&lines, 1)[0].len(), 1);
        // Wide characters take two cells each, and none is cut in half.
        let wide = Unlinked::Lost.note("ミニ", None);
        let row = &unlinked_note_rows(&wide, 40)[0];
        let at = |c: char| row.iter().find(|cell| cell.text == CellText::Char(c));
        let (mi, ni, lost) = (at('ミ').unwrap(), at('ニ').unwrap(), at('l').unwrap());
        assert_eq!((ni.x - mi.x, lost.x - ni.x), (2, 3));
        assert!(mi.flags & cell_flags::WIDE != 0 && lost.flags & cell_flags::WIDE == 0);
        assert_eq!(row.iter().map(|c| c.x).min(), Some(0));
        // (With a cell left over, one that would take two is left out.)
        for (cols, last) in [(16, 14), (17, 16)] {
            let row = &unlinked_note_rows(&wide, cols)[0];
            let end = row.iter().max_by_key(|c| c.x).unwrap();
            assert_eq!((end.x, &end.text), (last, &CellText::Char('…')));
            assert_eq!(
                row.iter().any(|c| c.text == CellText::Char('ミ')),
                cols == 17
            );
        }
        let row = &unlinked_note_rows(&["ミニミニ".to_owned()], 4)[0];
        assert_eq!(row.iter().map(|c| c.x).collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn the_sign_of_no_connection_keeps_inside_its_preview_and_off_the_marker() {
        let cell = Vec2::new(16.0, 34.0) * AGENTS_MARK_SCALE;
        let (scale, button) = (2.0, 50.0);
        let full = Vec2::new(280.0, 190.0);
        // With nothing else on the preview it is in the middle, half the
        // preview's height across: but no larger than is useful, and no
        // smaller than can be read.
        assert_eq!(unlinked_place(full, None, scale), (Vec2::ZERO, 80.0));
        assert_eq!(unlinked_place(full * 0.5, None, scale), (Vec2::ZERO, 48.0));
        assert_eq!(unlinked_place(full * 0.3, None, scale), (Vec2::ZERO, 32.0));
        // A preview smaller than that is covered, and no more than covered.
        let tiny = Vec2::new(40.0, 20.0);
        assert_eq!(unlinked_place(tiny, None, scale), (Vec2::ZERO, 20.0));
        assert_eq!(unlinked_place(Vec2::ZERO, None, scale), (Vec2::ZERO, 0.0));

        // Where the marker of running subagents is, from the middle of its
        // preview, and how large.
        let marker_at = |count: usize, preview: Vec2, cell: Vec2, button: f32, scale: f32| {
            let size = match AgentsMark::fitting(count, preview, preview.y, cell, button, scale) {
                AgentsMark::Count(text) => Vec2::new(text.chars().count() as f32 * cell.x, cell.y),
                AgentsMark::Dot => Vec2::splat(AgentsMark::dot(preview, preview.y, scale)),
                AgentsMark::None => return None,
            };
            let from_corner = AgentsMark::offset(preview, preview.y, size, scale);
            let centre = (from_corner - preview / 2.0) * Vec2::new(1.0, -1.0);
            Some((centre, size))
        };
        let marker = |count: usize, preview: Vec2| marker_at(count, preview, cell, button, scale);
        // Words under the middle of a preview: the sign moves up.
        let (at, size) = unlinked_place(full * 0.55, marker(2, full * 0.55), scale);
        assert!(at.x == 0.0 && at.y < 0.0 && size >= 32.0, "{at} {size}");
        // A small marker well off in the corner of a wide one: the sign
        // stays as it is. One that the sign would just touch: it stays in
        // the middle, a little smaller.
        let wide = Vec2::new(280.0, 100.0);
        let corner = |x: f32| Some((Vec2::new(x, 30.0), Vec2::new(40.0, 27.0)));
        assert_eq!(unlinked_place(wide, None, scale), (Vec2::ZERO, 50.0));
        assert_eq!(
            unlinked_place(wide, corner(-100.0), scale),
            (Vec2::ZERO, 50.0)
        );
        assert_eq!(
            unlinked_place(wide, corner(-45.0), scale),
            (Vec2::ZERO, 46.0)
        );

        // At every size the stack uses (down to a third of this one, two
        // to a row in a narrow window), with any marker or none, the sign
        // is inside its preview, large enough to read, and off the marker.
        // On a screen with a pixel to the point as well, where rounding
        // counts for twice as much.
        for (step, scale) in (66..=200).flat_map(|step| [(step, 2.0), (step, 1.0)]) {
            let k = scale / 2.0;
            let preview = full * k * (step as f32 / 200.0);
            for count in [0, 2, 12, 64] {
                let marker = marker_at(count, preview, cell * k, button * k, scale);
                let (at, size) = unlinked_place(preview, marker, scale);
                let reach = at.abs() + Vec2::splat(size / 2.0);
                assert!(
                    reach.x <= preview.x / 2.0 && reach.y <= preview.y / 2.0 + 0.5,
                    "{preview}: {at} {size}"
                );
                assert!(size >= UNLINKED_LEAST * scale * 0.6, "{preview}: {size}");
                if let Some((centre, extent)) = marker {
                    let apart = (at - centre).abs() - extent / 2.0 - Vec2::splat(size / 2.0);
                    assert!(
                        apart.max_element() >= 0.0,
                        "{preview}: {at} {size} on {centre} {extent}"
                    );
                }
            }
        }
    }
}
