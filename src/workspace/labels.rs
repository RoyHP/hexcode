//! What is written about a session, and drawing it: the label under its
//! preview and the one above its window.
//!
//! What a label says is a `LabelText` (`slot` makes one of a session),
//! and `label_rows` lays that out in cells: what goes first when there is
//! no room for all of it is decided there. The colours that most of the
//! window's words are written in are here too.
//!
//! A label is a small picture of its own (`Label`), which knows what it
//! was drawn from and is drawn again only when that has changed. So are a
//! heading, a tag, the words of a sign and the usage readout, and those of
//! the main window are seen to together, once a frame, in `draw_labels`;
//! what each says and where it goes is with what it belongs to.

use super::*;

pub(super) const LABEL_COLOR: [u8; 3] = [0xc8, 0xcc, 0xd4];
/// The session's title, beside its name.
pub(super) const TITLE_COLOR: [u8; 3] = [0x98, 0x9e, 0xab];
/// The title of a session that is unread, under its preview.
pub(super) const UNREAD_COLOR: [u8; 3] = [0xff; 3];
/// A connection problem, in the title's place.
pub(super) const PROBLEM_COLOR: [u8; 3] = [0xe0, 0xa4, 0x5a];
/// The context meter when the window is getting full, and nearly full.
pub(super) const METER_HIGH: [u8; 3] = [0xf0, 0xa8, 0x4a];
pub(super) const METER_FULL: [u8; 3] = [0xff, 0x7a, 0x5c];
/// Remote control is on: the session can be driven from claude.ai and the
/// phone app.
pub(super) const RC_MARK: &str = "RC";
pub(super) const RC_COLOR: [u8; 3] = [0x4e, 0xc9, 0x6f];
/// A session whose usage is being paid for beyond a subscription plan.
pub(super) const PAID_COLOR: [u8; 3] = [0xff, 0x45, 0x45];
/// Chip colours for sessions on other machines: connected, and not.
pub(super) const CHIP_REMOTE: [u8; 3] = [0x7a, 0xb0, 0xff];
pub(super) const CHIP_OFFLINE: [u8; 3] = [0xff, 0xb4, 0x54];
pub(super) const CHIP_TEXT: [u8; 3] = [0x0c, 0x10, 0x18];

/// What a label shows: a machine chip (the machine's name, what its
/// connection is doing if it is down, and a colour), the session's name, its
/// title (or what is wrong with its connection), and what Claude Code
/// reports about it. Only what is drawn: a label is redrawn when this
/// changes, and not when, say, the cache expiry moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LabelText {
    pub(super) chip: Option<(String, Option<&'static str>, [u8; 3])>,
    pub(super) name: String,
    /// What sets it apart from the other sessions of its project.
    pub(super) lead: String,
    pub(super) title: Option<String>,
    /// The title slot holds a connection problem.
    pub(super) problem: bool,
    /// Share of the context window in use, in percent.
    pub(super) context: Option<u8>,
    /// What that is a share of, in tokens, when it is known: said after
    /// the percentage where there is room.
    pub(super) cap: Option<cap::Cap>,
    /// Model and effort, in the order they are dropped when space is
    /// short: the fullest form first.
    pub(super) details: Vec<String>,
    /// It has something to say that its user has not opened yet.
    pub(super) unread: bool,
    /// How the session is being paid for and what it has cost, when that
    /// is not a subscription plan: in full, and in short.
    pub(super) paid: Option<(String, String)>,
    /// That chip says nobody is signed in rather than what is being paid:
    /// it is in the colour of trouble, not of cost.
    pub(super) unsigned: bool,
    /// Remote control is on.
    pub(super) rc: bool,
    /// How many subagents the session has running.
    pub(super) agents: usize,
}

impl LabelText {
    /// How full the context window is, and a colour that says how worried
    /// to be about it.
    pub(super) fn meter(&self) -> Option<(String, [u8; 3])> {
        let used = self.context?;
        let color = match used {
            90.. => METER_FULL,
            70.. => METER_HIGH,
            _ => TITLE_COLOR,
        };
        Some((format!("{used}%"), color))
    }

    /// What that is a percentage of, as it is said after it where there
    /// is room: `·500k`, or `·~970k` for a cap that was worked out. A dot
    /// and no spaces, where it used to say " of ": the cap is in a quieter
    /// colour than the percentage, which is what tells the two apart, and
    /// under a preview three cells are a good part of the title's room.
    /// Nothing where the cap is not known.
    pub(super) fn cap_words(&self) -> Option<String> {
        self.context?;
        Some(format!("·{}", self.cap?.words()))
    }
}

/// What the percentage is of is said more quietly than the percentage.
pub(super) const CAP_COLOR: [u8; 3] = [0x72, 0x78, 0x86];
/// Under a preview the cap is said only where the title keeps this many
/// cells beside it (or all it needs, if that is less).
const CAP_LEAVES: usize = 14;

/// What a label's texture was drawn from, to tell when it is out of date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LabelKey {
    Session(LabelText),
    Tag(String),
    /// And how many cells its name has.
    Heading(HeadingText, usize),
    Usage(Vec<usage::Span>),
}

impl PartialEq<Vec<usage::Span>> for LabelKey {
    fn eq(&self, other: &Vec<usage::Span>) -> bool {
        matches!(self, Self::Usage(line) if line == other)
    }
}

impl PartialEq<LabelText> for LabelKey {
    fn eq(&self, other: &LabelText) -> bool {
        matches!(self, Self::Session(text) if text == other)
    }
}

impl PartialEq<String> for LabelKey {
    fn eq(&self, other: &String) -> bool {
        matches!(self, Self::Tag(text) if text == other)
    }
}

/// The cells of a session's label, `cols` wide: one line. Under a stack
/// preview it is the title (the project's name is in the heading above),
/// then remote control, cost and the context meter at the right. Above a
/// full-size window it is name and title, then model, effort, cost and the
/// meter at the right.
pub(super) fn label_rows(text: &LabelText, cols: usize, in_stack: bool) -> Vec<Vec<Cell>> {
    use crate::session::{char_cells, text_cells};
    let cell = |x: usize, c: char, fg: [u8; 3], bg: Option<[u8; 3]>, flags: u8| Cell {
        x: x as u16,
        text: if c == ' ' {
            CellText::None
        } else {
            CellText::Char(c)
        },
        fg,
        bg,
        flags,
        underline: UnderlineStyle::None,
        underline_color: fg,
    };
    // Write coloured runs from `x`, in at most `room` cells, ending with an
    // ellipsis if they do not fit. Returns the column after the last cell.
    let write = |row: &mut Vec<Cell>, mut x: usize, room: usize, runs: &[(&str, [u8; 3])]| {
        let needed: usize = runs.iter().map(|(t, _)| text_cells(t)).sum();
        let fits = needed <= room;
        let mut used = usize::from(!fits);
        let mut last = TITLE_COLOR;
        'runs: for (run, color) in runs {
            for c in run.chars() {
                let width = usize::from(char_cells(c));
                if used + width > room {
                    break 'runs;
                }
                if c != ' ' {
                    let mut placed = cell(x, c, *color, None, 0);
                    if width == 2 {
                        placed.flags |= cell_flags::WIDE;
                    }
                    row.push(placed);
                }
                x += width;
                used += width;
                last = *color;
            }
        }
        if !fits && room > 0 {
            row.push(cell(x, '…', last, None, 0));
            x += 1;
        }
        x
    };

    // Turn `cells` cells from `from` into a red chip: for a session being
    // paid for, which must not be missed even on a dimmed label.
    let chip_color = if text.unsigned {
        CHIP_OFFLINE
    } else {
        PAID_COLOR
    };
    let as_chip = |row: &mut Vec<Cell>, from: usize, cells: usize| {
        for x in from..from + cells {
            match row.iter_mut().find(|c| usize::from(c.x) == x) {
                Some(placed) => {
                    placed.bg = Some(chip_color);
                    placed.flags |= cell_flags::BOLD;
                }
                None => row.push(cell(x, ' ', CHIP_TEXT, Some(chip_color), 0)),
            }
        }
    };

    let mut first = Vec::new();
    let mut x = 0usize;
    // A session on another machine carries that machine's name on a
    // coloured chip, so it is never mistaken for a local one.
    let meter = text.meter();
    let meter_cells = meter.as_ref().map_or(0, |(m, _)| text_cells(m));
    let cap = text.cap_words();
    if let Some((machine, doing, color)) = &text.chip {
        // The chip never runs into the cost of a session being paid for,
        // or else the meter, and under a preview never crowds out the
        // name: there its colour alone says the connection is down (the
        // line below says why).
        let paid_cells = text.paid.as_ref().map_or(0, |(long, short)| {
            text_cells(if in_stack { short } else { long })
        });
        let room = cols.saturating_sub(match (paid_cells, meter_cells) {
            (0, 0) => 0,
            (0, meter) => meter + 1,
            (paid, _) => paid + 1,
        });
        // Under a preview the heading above names the machine: there the
        // chip only says that the connection is down, in a word or, when
        // that would leave the title no room, by its colour alone.
        let chip = match doing {
            _ if !in_stack => Some(match doing {
                Some(doing) => format!(" {machine} {doing} "),
                None => format!(" {machine} "),
            }),
            Some(doing) if text_cells(doing) + 2 + 8 <= room => Some(format!(" {doing} ")),
            Some(_) => Some(" … ".to_owned()),
            None => None,
        };
        for c in chip.iter().flat_map(|chip| chip.chars()) {
            let width = usize::from(char_cells(c));
            if x + width > room {
                break;
            }
            let mut placed = cell(x, c, CHIP_TEXT, Some(*color), cell_flags::BOLD);
            if width == 2 {
                placed.flags |= cell_flags::WIDE;
            }
            first.push(placed);
            x += width;
        }
        if chip.is_some() {
            x += 1;
        }
    }
    const DOT: &str = " · ";
    let title_color = if text.problem {
        PROBLEM_COLOR
    } else {
        TITLE_COLOR
    };
    // How many subagents are running is said after everything else on the
    // left, and only where all of that fits beside it: it is the first
    // thing to go.
    let agents = agents_text(text.agents);
    let agents_fit = |runs: &[(&str, [u8; 3])], room: usize| {
        let needed: usize = runs.iter().map(|(t, _)| text_cells(t)).sum();
        text.agents > 0 && needed + text_cells(DOT) + text_cells(&agents) <= room
    };

    if in_stack {
        // What sets it apart and its title, and at the right end of the
        // line: remote control if it is on, the cost if the session is
        // being paid for, the meter. When they do not all fit (under a
        // preview half the usual width, say), the remote control mark
        // goes, then the meter; the cost stays, whatever else has to
        // give. The title is cut short, with an ellipsis, to what is left.
        let mut right: Vec<(&str, [u8; 3], bool)> = Vec::new();
        if text.rc {
            right.push((RC_MARK, RC_COLOR, false));
        }
        if let Some((_, paid)) = &text.paid {
            right.push((paid, CHIP_TEXT, true));
        }
        if let Some((meter, color)) = &meter {
            right.push((meter, *color, false));
        }
        let width = |right: &[(&str, [u8; 3], bool)]| -> usize {
            right.iter().map(|(t, ..)| text_cells(t) + 1).sum()
        };
        let all = right.len();
        while let Some(goes) = right.iter().position(|(_, _, chip)| !chip) {
            // The mark makes way while the title has less than a word or
            // two; the meter only when the title would have next to
            // nothing.
            let least = match right[goes].0 {
                RC_MARK => 8,
                _ if cols < 12 => 3,
                _ => 4,
            };
            if x + least + width(&right) <= cols {
                break;
            }
            right.remove(goes);
        }
        let room = cols.saturating_sub(x + width(&right));
        // What the percentage is of comes after it, and is the first
        // thing to go: it is said only where nothing else has had to make
        // way, and (below) where the title and the subagents keep their
        // room beside it.
        let cap = cap.filter(|_| meter.is_some() && right.len() == all);
        let mut runs: Vec<(&str, [u8; 3])> = Vec::new();
        if !text.lead.is_empty() {
            let color = if text.unread {
                UNREAD_COLOR
            } else {
                LABEL_COLOR
            };
            runs.push((&text.lead, color));
        }
        match &text.title {
            Some(title) => {
                let color = match (text.problem, runs.is_empty()) {
                    (true, _) => PROBLEM_COLOR,
                    (false, _) if text.unread => UNREAD_COLOR,
                    (false, true) => LABEL_COLOR,
                    (false, false) => TITLE_COLOR,
                };
                if !runs.is_empty() {
                    runs.push((DOT, TITLE_COLOR));
                }
                runs.push((title, color));
            }
            // Nothing to call it yet but its project.
            None if runs.is_empty() => runs.push((&text.name, TITLE_COLOR)),
            None => {}
        }
        let cap = cap.filter(|cap| {
            let left: usize = runs.iter().map(|(t, _)| text_cells(t)).sum();
            let less = room.saturating_sub(text_cells(cap));
            left.min(CAP_LEAVES) + text_cells(cap) <= room
                && (agents_fit(&runs, less) || !agents_fit(&runs, room))
        });
        let cap_cells = cap.as_ref().map_or(0, |cap| text_cells(cap));
        let room = room - cap_cells;
        if agents_fit(&runs, room) {
            runs.push((DOT, TITLE_COLOR));
            runs.push((&agents, AGENTS_COLOR));
        }
        write(&mut first, x, room, &runs);
        let mut at = cols.saturating_sub(width(&right).saturating_sub(1) + cap_cells);
        first.retain(|c| usize::from(c.x) < at);
        for (item, color, chip) in &right {
            let cells = text_cells(item);
            write(&mut first, at, cells, &[(item, *color)]);
            if *chip {
                as_chip(&mut first, at, cells);
            }
            at += cells + 1;
        }
        // (The meter is the last of them: the cap goes straight after it.)
        if let Some(cap) = &cap {
            write(&mut first, at - 1, cap_cells, &[(cap, CAP_COLOR)]);
        }
        first.retain(|c| usize::from(c.x) < cols);
        return vec![first];
    }

    // One line. The right-hand side gives way before the name and title do:
    // the fullest form of the details that leaves them room is used.
    let left: usize = text_cells(&text.name) + text.title.as_ref().map_or(0, |t| text_cells(t) + 3);
    let wanted = (x + left).min(x + 28);
    // Remote control and a session being paid for say so first, and give
    // way last: the cost to its short form, the mark altogether, when even
    // a few letters of the name would not fit beside them. The cost is
    // never left out.
    let name_room = x + text_cells(&text.name).min(8) + 3;
    let rc_cells = if text.rc { text_cells(RC_MARK) + 3 } else { 0 };
    let paid = text.paid.as_ref().map(|(long, short)| {
        if name_room + rc_cells + text_cells(long) <= cols {
            long
        } else {
            short
        }
    });
    let mut right: Vec<(&str, [u8; 3], bool)> = Vec::new();
    if text.rc && name_room + rc_cells + paid.map_or(0, |p| text_cells(p)) <= cols {
        right.push((RC_MARK, RC_COLOR, false));
    }
    if let Some(paid) = paid {
        right.push((paid, CHIP_TEXT, true));
    }
    let kept: usize = right.iter().map(|(t, ..)| text_cells(t) + 3).sum();
    let mut detail = text.details.iter().find(|d| {
        wanted + 3 + kept + text_cells(d) + if meter_cells > 0 { meter_cells + 3 } else { 0 }
            <= cols
    });
    // What the percentage is of comes straight after it. Where there is
    // a cap to say, it is the name and title that come first, whole: the
    // cap is said only where they lose nothing by it. The effort makes
    // way for it, and then the model; when the cap will not fit beside
    // the whole title even with those gone, it goes too, and only then
    // is the title cut short, to all the room there is.
    let whole = x + left;
    let cap = cap.filter(|_| meter_cells > 0).and_then(|cap| {
        let beside = |detail: Option<&String>| {
            whole
                + 3
                + kept
                + detail.map_or(0, |d| text_cells(d) + 3)
                + meter_cells
                + text_cells(&cap)
                <= cols
        };
        detail = text.details.iter().find(|d| beside(Some(d)));
        (detail.is_some() || beside(None)).then_some(cap)
    });
    if let Some(detail) = &detail {
        right.push((detail, TITLE_COLOR, false));
    }
    if let Some((meter, color)) = &meter
        && wanted + 3 + kept + meter_cells <= cols
    {
        right.push((meter, *color, false));
    }
    // With dots between them.
    let right_cells: usize = right.iter().map(|(t, ..)| text_cells(t)).sum::<usize>()
        + right.len().saturating_sub(1) * text_cells(DOT);
    let room = cols.saturating_sub(x + if right_cells > 0 { right_cells + 3 } else { 0 });
    let mut runs = vec![(text.name.as_str(), LABEL_COLOR)];
    if let Some(title) = &text.title {
        runs.push((DOT, TITLE_COLOR));
        runs.push((title, title_color));
    }
    let cap_cells = cap.as_ref().map_or(0, |cap| text_cells(cap));
    let (right_cells, room) = (right_cells + cap_cells, room.saturating_sub(cap_cells));
    if agents_fit(&runs, room) {
        runs.push((DOT, TITLE_COLOR));
        runs.push((&agents, AGENTS_COLOR));
    }
    write(&mut first, x, room, &runs);
    let mut at = cols.saturating_sub(right_cells);
    first.retain(|c| usize::from(c.x) < at);
    for (i, (item, color, chip)) in right.iter().enumerate() {
        if i > 0 {
            write(&mut first, at, text_cells(DOT), &[(DOT, TITLE_COLOR)]);
            at += text_cells(DOT);
        }
        let cells = text_cells(item);
        write(&mut first, at, cells, &[(item, *color)]);
        if *chip {
            as_chip(&mut first, at, cells);
        }
        at += cells;
    }
    // (The meter is the last of them: the cap goes straight after it.)
    if let Some(cap) = &cap {
        write(&mut first, at, cap_cells, &[(cap, CAP_COLOR)]);
    }
    first.retain(|c| usize::from(c.x) < cols);
    vec![first]
}

/// A line of text drawn under a stack preview.
pub(super) struct Label {
    pub(super) text: LabelKey,
    pub(super) surface: TermSurface,
    pub(super) tile: TileGpu,
}

/// Whether the label above a window says `said`, which is in the place of
/// its title, to the end, in so many cells.
pub(super) fn says_all(text: &LabelText, cols: u16, said: &str) -> bool {
    let rows = label_rows(text, usize::from(cols), false);
    let mut line = vec![' '; usize::from(cols) + 1];
    for cell in rows.iter().flatten() {
        if let (CellText::Char(c), Some(at)) = (&cell.text, line.get_mut(usize::from(cell.x))) {
            *at = *c;
        }
    }
    // (A letter two cells wide has a blank after it.)
    let plain = |text: &mut dyn Iterator<Item = char>| -> String {
        text.filter(|c| !c.is_whitespace()).collect()
    };
    plain(&mut line.into_iter()).contains(&plain(&mut said.chars()))
}

/// Draw a session's label into a texture of its own.
pub(super) fn session_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    text: &LabelText,
    grid: Grid,
    in_stack: bool,
) -> Label {
    let rows = label_rows(text, usize::from(grid.cols), in_stack);
    let mut surface = term.create_surface(gpu, grid, true);
    let frame = Frame {
        rows: grid.rows,
        full: true,
        changed: rows
            .into_iter()
            .enumerate()
            .map(|(y, cells)| (y as u16, cells))
            .collect(),
        bg: BACKGROUND,
        cursor: None,
        composing: None,
    };
    term.draw(gpu, encoder, &mut surface, frame);
    let tile = scene.create_tile(gpu, &surface.view);
    Label {
        text: LabelKey::Session(text.clone()),
        surface,
        tile,
    }
}

/// The cells of a small chip of text, and how many it takes.
pub(super) fn chip_cells(text: &str) -> (Vec<Cell>, u16) {
    let mut x = 0;
    let mut cells = Vec::new();
    for c in text.chars() {
        let width = char_cells(c);
        cells.push(Cell {
            x,
            text: if c == ' ' {
                CellText::None
            } else {
                CellText::Char(c)
            },
            fg: LABEL_COLOR,
            // Darker than a terminal, which it lies on.
            bg: Some(BUBBLE_FILL),
            flags: if width == 2 { cell_flags::WIDE } else { 0 },
            underline: UnderlineStyle::None,
            underline_color: LABEL_COLOR,
        });
        x += width;
    }
    (cells, x)
}

impl Workspace {
    /// Render label textures that are missing or out of date.
    pub(super) fn draw_labels(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let cell = self.term.cell_metrics();
        let cell_w = cell.width as f32 * self.layout.label_scale;
        let columns = |width: f32| (width / cell_w).floor().clamp(4.0, 200.0) as u16;
        // Two to a row, a label has the width of its own preview and not
        // a cell more: nothing may reach into the place beside it.
        let stack_cols = if self.rows.columns > 1 {
            (self.rows.cell_w / cell_w).floor().clamp(1.0, 200.0) as u16
        } else {
            columns(self.rows.cell_w)
        };
        // A full-size window has room for the whole title: its width, less
        // the tags that share the strip above the focused one.
        let margin = 48.0 * self.scale;
        let (active, second) = (self.active, self.second);
        let guard_on = self.options.config.billing_guard;
        let note_cols = self.billing_note_cols();
        let tile_w = self.layout.tile.0;
        let focused_cols = self.focused_label_cols();
        let beside_cols = columns(tile_w - margin);
        let preview = Vec2::new(tile_w, self.layout.tile.1) * self.layout.stack_scale;
        let mark_cell = Vec2::new(cell.width as f32, cell.height as f32) * AGENTS_MARK_SCALE;

        // The markers at the edges of a scrolled stack. (Before the
        // previews: a badge keeps out from under them, and where they are
        // is worked out from their pictures.)
        let most = usize::from(columns(self.layout.preview_w));
        for (edge, mark) in self.scroll.marks.iter_mut().enumerate() {
            if mark.waiting + mark.working == 0 {
                mark.label = None;
                continue;
            }
            let cells = edge_mark_cells(edge == 0, mark.waiting, mark.working, most);
            let text = format!("{edge}:{}:{}", mark.waiting, mark.working);
            let mark_grid = Grid {
                cols: cells.len() as u16,
                rows: 1,
                cell_w: cell.width,
                cell_h: cell.height,
                pad: 0,
                top: 0,
            };
            if mark
                .label
                .as_ref()
                .is_some_and(|l| l.text == text && l.surface.grid() == mark_grid)
            {
                continue;
            }
            let mut surface = self.term.create_surface(&self.gpu, mark_grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(0, cells)],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            mark.label = Some(Label {
                text: LabelKey::Tag(text),
                surface,
                tile,
            });
        }

        let rooms: Vec<badge::Room> = self
            .slots
            .iter()
            .map(|slot| self.preview_room(slot))
            .collect();
        for (slot, room) in self.slots.iter_mut().zip(rooms) {
            let id = Some(slot.session.id);
            let text = slot.label_text();
            // Under its preview, always.
            let grid = Grid {
                cols: stack_cols,
                rows: 1,
                cell_w: cell.width,
                cell_h: cell.height,
                pad: 0,
                top: 0,
            };
            // What its preview says of it along its own bottom edge is
            // not said under it again. That is worked out here, once, and
            // only when what it depends on has changed; and the line is
            // drawn again only when what it says has.
            slot.badge.settle(&text, room, stack_cols);
            let under = slot.badge.under(&text);
            if !slot
                .label
                .as_ref()
                .is_some_and(|l| l.text == *under && l.surface.grid() == grid)
            {
                slot.label = Some(session_label(
                    &mut self.term,
                    &self.gpu,
                    &self.scene,
                    encoder,
                    under,
                    grid,
                    true,
                ));
            }
            // In its preview's bottom-right corner: remote control, and
            // how full the context window is; in the bottom-left, for a
            // session on another machine, the machine's name.
            slot.badge
                .draw(&mut self.term, &self.gpu, &self.scene, encoder, grid);
            // On its preview, while it has subagents running: how many.
            match slot.badge.row().agents.clone() {
                AgentsMark::Count(count) => {
                    let grid = Grid {
                        cols: count.chars().count() as u16,
                        ..grid
                    };
                    if !slot
                        .agents_mark
                        .as_ref()
                        .is_some_and(|l| l.text == count && l.surface.grid() == grid)
                    {
                        slot.agents_mark = Some(agents_mark_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            count,
                            grid,
                        ));
                    }
                }
                AgentsMark::Dot | AgentsMark::None => slot.agents_mark = None,
            }
            // Across the top of its preview, while the plan does not cover
            // it or nobody is signed in: a band that says so, in as many
            // words as the preview has room for.
            let band = AgentsMark::margin(preview, self.scale);
            let band_cols = ((preview.x - 2.0 * band) / mark_cell.x)
                .floor()
                .clamp(0.0, 200.0) as u16;
            match slot.billed().filter(|billed| !billed.mark().is_empty()) {
                Some(billed) if band_cols > 0 => {
                    let grid = Grid {
                        cols: band_cols,
                        ..grid
                    };
                    let words = billing_mark_words(billed.mark(), usize::from(band_cols));
                    let color = billing_color(billed);
                    let key = format!("{words}\n{color:?}");
                    if !slot
                        .billing_mark
                        .as_ref()
                        .is_some_and(|l| l.text == key && l.surface.grid() == grid)
                    {
                        let cells = billing_mark_cells(words, usize::from(band_cols), color);
                        slot.billing_mark = Some(note_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            vec![cells],
                            key,
                            grid,
                        ));
                    }
                }
                _ => slot.billing_mark = None,
            }
            // Above its window, while it has one.
            if !(id == active || id == second) {
                if slot.pane.is_none() {
                    slot.pane_label = None;
                    slot.unlinked_note = None;
                    slot.billing_note = None;
                    slot.guard_note = None;
                }
                continue;
            }
            // Over its window, while its connection is down: what is
            // happening, in as many cells as the longest line takes and
            // no more than fit across the window with room to spare. A
            // window too narrow for a few words has the sign alone.
            let wide_enough = beside_cols >= 14;
            match slot.unlinked_note().filter(|_| wide_enough) {
                Some(lines) => {
                    let cells = |line: &String| crate::session::text_cells(line);
                    let longest = lines.iter().map(cells).max().unwrap_or(0);
                    let most = usize::from(beside_cols).saturating_sub(6).max(4);
                    let grid = Grid {
                        cols: longest.clamp(1, most) as u16,
                        rows: lines.len() as u16,
                        ..grid
                    };
                    let text = lines.join("\n");
                    if !slot
                        .unlinked_note
                        .as_ref()
                        .is_some_and(|l| l.text == text && l.surface.grid() == grid)
                    {
                        slot.unlinked_note = Some(note_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            unlinked_note_rows(&lines, usize::from(grid.cols)),
                            text,
                            grid,
                        ));
                    }
                }
                None => slot.unlinked_note = None,
            }
            // Above its terminal, while the plan does not cover it or
            // nobody is signed in: what is the case, in the fullest words
            // the window has room for.
            let forms = slot.billing_note();
            let most = note_cols;
            match fitting_form(&forms, most).filter(|_| most >= 8) {
                Some(words) => {
                    let color = slot.billed().map_or(PAID_COLOR, billing_color);
                    let lines: Vec<(&str, NoteStyle)> = words
                        .lines()
                        .map(|line| (line, NoteStyle::bold(CHIP_TEXT)))
                        .collect();
                    let grid = Grid {
                        cols: lines_cells(words).clamp(1, most) as u16,
                        rows: lines.len() as u16,
                        ..grid
                    };
                    let key = format!("{words}\n{color:?}");
                    if !slot
                        .billing_note
                        .as_ref()
                        .is_some_and(|l| l.text == key && l.surface.grid() == grid)
                    {
                        slot.billing_note = Some(note_label(
                            &mut self.term,
                            &self.gpu,
                            &self.scene,
                            encoder,
                            note_rows(&lines, usize::from(grid.cols)),
                            key,
                            grid,
                        ));
                    }
                }
                None => slot.billing_note = None,
            }
            // Over the middle of its window, while typing is held back
            // from it: that it is, and how to go on.
            if slot.guarded(guard_on) && wide_enough {
                let most = usize::from(beside_cols).saturating_sub(10).max(4);
                let lines = guard_lines(most);
                let cells = |(line, _): &(&str, NoteStyle)| crate::session::text_cells(line);
                let longest = lines.iter().map(cells).max().unwrap_or(0);
                let grid = Grid {
                    cols: longest.clamp(1, most) as u16,
                    rows: lines.len() as u16,
                    ..grid
                };
                if !slot
                    .guard_note
                    .as_ref()
                    .is_some_and(|l| l.surface.grid() == grid)
                {
                    slot.guard_note = Some(note_label(
                        &mut self.term,
                        &self.gpu,
                        &self.scene,
                        encoder,
                        note_rows(&lines, usize::from(grid.cols)),
                        lines.map(|(line, _)| line).join("\n"),
                        grid,
                    ));
                }
            } else {
                slot.guard_note = None;
            }
            let grid = Grid {
                cols: if id == active {
                    focused_cols
                } else {
                    beside_cols
                },
                rows: 1,
                ..grid
            };
            if !slot
                .pane_label
                .as_ref()
                .is_some_and(|l| l.text == text && l.surface.grid() == grid)
            {
                slot.pane_label = Some(session_label(
                    &mut self.term,
                    &self.gpu,
                    &self.scene,
                    encoder,
                    &text,
                    grid,
                    false,
                ));
            }
        }
        // Headings are drawn larger than labels, so fewer cells fit.
        let rooms: Vec<(u16, usize)> = (0..self.headings.len())
            .map(|index| self.heading_room(index))
            .collect();
        let grid = Grid {
            cols: 4,
            rows: 1,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: 0,
            top: 0,
        };

        // A machine's heading has no star before it, and the whole width
        // of the column; its chip says how the connections to it are now.
        // (Whether it says how many sessions it has in words was worked
        // out when the stack was put in order, with the others': see
        // `arrange`.)
        let machine_grid = Grid {
            cols: self.machine_cols() as u16,
            ..grid
        };
        for index in 0..self.headings.len() {
            if self.headings[index].machine().is_none() {
                continue;
            }
            let sessions = &self.headings[index].sessions;
            let now = (self.any_down(sessions), self.delay_of(sessions));
            if let HeadingText::Machine { down, delay, .. } = &mut self.headings[index].text {
                (*down, *delay) = now;
            }
        }

        // The heading over each project in the stack, and over each
        // other machine's projects.
        for (heading, (cols, room)) in self.headings.iter_mut().zip(rooms) {
            let grid = match &heading.text {
                HeadingText::Project(_) => Grid { cols, ..grid },
                HeadingText::Machine { .. } => machine_grid,
            };
            let is_it = |of: &LabelKey| matches!(of, LabelKey::Heading(text, its) if *text == heading.text && *its == room);
            if heading
                .label
                .as_ref()
                .is_some_and(|l| is_it(&l.text) && l.surface.grid() == grid)
            {
                continue;
            }
            heading.line = match &heading.text {
                HeadingText::Project(_) => None,
                HeadingText::Machine {
                    name,
                    sessions,
                    delay,
                    words,
                    ..
                } => Some(sections::line(
                    name,
                    *sessions,
                    *delay,
                    usize::from(grid.cols),
                    *words,
                )),
            };
            let mut surface = self.term.create_surface(&self.gpu, grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(
                    0,
                    heading_cells(&heading.text, usize::from(grid.cols), room),
                )],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            heading.label = Some(Label {
                text: LabelKey::Heading(heading.text.clone(), room),
                surface,
                tile,
            });
        }

        // The tags above the active window: small chips of their own.
        for index in 0..self.tags.len() {
            let text = self.tag_text(index);
            if text.is_empty() {
                self.tags[index] = None;
                continue;
            }
            let tag_grid = Grid {
                cols: text.chars().count() as u16,
                ..grid
            };
            if self.tags[index]
                .as_ref()
                .is_some_and(|t| t.text == text && t.surface.grid() == tag_grid)
            {
                continue;
            }
            // An update stands out from the everyday tags.
            // The version is plain text, with no chip behind it.
            // So does a dictation that is on, on its own tags.
            let (fg, face) = match index {
                UPDATE_TAG => (CHIP_TEXT, Some(UPDATE_FACE)),
                VERSION_TAG => (LABEL_COLOR, None),
                DICTATE_TAG if self.dictation_live() => {
                    (dictating::LIVE_TEXT, Some(dictating::LIVE_FACE))
                }
                _ => (LABEL_COLOR, Some(TAG_FACE)),
            };
            let cells = text
                .chars()
                .enumerate()
                .map(|(x, c)| Cell {
                    x: x as u16,
                    // A download's bar is one line across the chip: the
                    // part that has arrived in the ink of the words beside
                    // it, the part still to come a faint track. (Drawn as
                    // blocks, the dark part read as the hollow one, and
                    // the bar seemed to empty as it filled.)
                    text: match c {
                        ' ' => CellText::None,
                        '█' | '░' => CellText::Char('━'),
                        c => CellText::Char(c),
                    },
                    fg: if c == '░' { UPDATE_TRACK } else { fg },
                    bg: face,
                    // (The microphone on dictation's tags is two cells
                    // wide; the cell after it is its own.)
                    flags: if char_cells(c) == 2 {
                        cell_flags::WIDE
                    } else {
                        0
                    },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                })
                .collect();
            // (That for the changes has colours of its own.)
            let cells = match index {
                CHANGES_TAG => changes::tag_cells(&text),
                _ => cells,
            };
            let mut surface = self.term.create_surface(&self.gpu, tag_grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(0, cells)],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            self.tags[index] = Some(Label {
                text: LabelKey::Tag(text),
                surface,
                tile,
            });
        }

        'usage: {
            // The usage readout: plain text like the version, in colours of
            // its own.
            let line = &self.readout.shown;
            if line.is_empty() {
                self.readout.label = None;
                break 'usage;
            }
            let usage_grid = Grid {
                cols: usage::width(line) as u16,
                ..grid
            };
            if self
                .readout
                .label
                .as_ref()
                .is_some_and(|l| l.text == *line && l.surface.grid() == usage_grid)
            {
                break 'usage;
            }
            let mut surface = self.term.create_surface(&self.gpu, usage_grid, true);
            let frame = Frame {
                rows: 1,
                full: true,
                changed: vec![(0, usage_cells(line))],
                bg: BACKGROUND,
                cursor: None,
                composing: None,
            };
            self.term.draw(&self.gpu, encoder, &mut surface, frame);
            let tile = self.scene.create_tile(&self.gpu, &surface.view);
            self.readout.label = Some(Label {
                text: LabelKey::Usage(line.clone()),
                surface,
                tile,
            });
        }
        let within = self.said_within();
        if let Some(said) = &mut self.said {
            said.draw(&mut self.term, &self.gpu, &self.scene, encoder, within);
        }
        // Where the link pointed at goes, when its text does not say.
        let Some(text) = self.link_note_wanted() else {
            self.link_note = None;
            return;
        };
        if self
            .link_note
            .as_ref()
            .is_some_and(|note| note.text == text)
        {
            return;
        }
        let (cells, cols) = chip_cells(&text);
        let mut surface = self
            .term
            .create_surface(&self.gpu, Grid { cols, ..grid }, true);
        let frame = Frame {
            rows: 1,
            full: true,
            changed: vec![(0, cells)],
            bg: BACKGROUND,
            cursor: None,
            composing: None,
        };
        self.term.draw(&self.gpu, encoder, &mut surface, frame);
        let tile = self.scene.create_tile(&self.gpu, &surface.view);
        self.link_note = Some(Label {
            text: LabelKey::Tag(text),
            surface,
            tile,
        });
    }

    /// Where the label under a session's stack preview goes.
    pub(super) fn stack_label_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(&'a Label, TileParams)> {
        let label = slot.label.as_ref()?;
        let l = &self.layout;
        let size =
            Vec2::new(label.surface.width() as f32, label.surface.height() as f32) * l.label_scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        // The label starts at the left of the preview's place, which is
        // wider than the preview when the windows are tall and narrow.
        let column = pose.x - tile.x / 2.0 - self.rows.lead + size.x / 2.0;
        let center = Vec2::new(column, pose.y + tile.y / 2.0 + l.label_gap + size.y / 2.0)
            .round()
            .extend(pose.z);
        // Entries with nothing to say are set back a little.
        let quiet = if slot.glow_level > 0.02
            || slot.machine().is_some()
            || slot.mark_level > 0.02
            || slot.reading.shows()
        {
            0.0
        } else {
            0.35
        };
        Some((
            label,
            TileParams {
                dim: quiet,
                ..TileParams::plain(center, size)
            },
        ))
    }

    /// Where the label above a session's full-size window goes. It travels
    /// with the window, and fades as the window shrinks back to its preview.
    pub(super) fn pane_label_params<'a>(
        &self,
        slot: &'a Slot,
        pose: Pose,
    ) -> Option<(&'a Label, TileParams)> {
        let label = slot.pane_label.as_ref()?;
        let l = &self.layout;
        let span = (1.0 - l.stack_scale).max(0.001);
        let t = ((pose.scale - l.stack_scale) / span).clamp(0.0, 1.0);
        let size =
            Vec2::new(label.surface.width() as f32, label.surface.height() as f32) * l.label_scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let center = Vec2::new(
            pose.x - tile.x / 2.0 + size.x / 2.0 + 6.0 * self.scale,
            pose.y - tile.y / 2.0 - l.label_gap - size.y / 2.0,
        )
        .round()
        .extend(pose.z);
        Some((
            label,
            TileParams {
                opacity: t * t * t,
                ..TileParams::plain(center, size)
            },
        ))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn a_session_nobody_is_signed_in_to_says_so_on_a_chip_of_another_colour() {
        let text = LabelText {
            chip: None,
            paid: Some((" not signed in ".into(), " no login ".into())),
            unsigned: true,
            rc: false,
            ..paid_text()
        };
        let chip = |row: &[Cell], color: [u8; 3]| -> String {
            let mut cells: Vec<&Cell> = row.iter().filter(|c| c.bg == Some(color)).collect();
            cells.sort_by_key(|c| c.x);
            cells
                .iter()
                .map(|c| match &c.text {
                    CellText::Char(c) => *c,
                    _ => ' ',
                })
                .collect()
        };
        // Above its window in full, under its preview in short: in the
        // colour of trouble, and nothing in the colour of cost.
        let above = &label_rows(&text, 80, false)[0];
        assert_eq!(chip(above, CHIP_OFFLINE), " not signed in ");
        assert_eq!(chip(above, PAID_COLOR), "");
        let under = &label_rows(&text, 24, true)[0];
        assert_eq!(chip(under, CHIP_OFFLINE), " no login ");
        // One that is being paid for is as it was.
        let paid = &label_rows(&paid_text(), 80, false)[0];
        assert_eq!(chip(paid, PAID_COLOR), " credits $12.34 ");
    }

    fn paid_text() -> LabelText {
        LabelText {
            chip: Some((
                "mac-studio".into(),
                Some("reconnecting"),
                [0x5b, 0x8d, 0xd9],
            )),
            name: "hexcode".into(),
            lead: String::new(),
            title: Some("Fix the login bug".into()),
            problem: false,
            context: Some(45),
            cap: None,
            details: vec!["Fable 5.2 · high".into(), "Fable 5.2".into()],
            paid: Some((" credits $12.34 ".into(), " $12.34 ".into())),
            unsigned: false,
            rc: true,
            agents: 0,
            unread: false,
        }
    }

    /// The text of a row, and the text on the red chip within it.
    pub(in crate::workspace) fn read(row: &[Cell]) -> (String, String) {
        let mut cells: Vec<&Cell> = row.iter().collect();
        cells.sort_by_key(|c| c.x);
        // No two cells may claim the same place.
        for pair in cells.windows(2) {
            assert_ne!(pair[0].x, pair[1].x, "two cells at column {}", pair[0].x);
        }
        let text = |cells: &[&Cell]| -> String {
            cells
                .iter()
                .map(|c| match &c.text {
                    CellText::Char(c) => *c,
                    _ => ' ',
                })
                .collect()
        };
        let chip: Vec<&Cell> = cells
            .iter()
            .copied()
            .filter(|c| c.bg == Some(PAID_COLOR))
            .collect();
        (text(&cells), text(&chip))
    }

    #[test]
    fn the_cost_of_a_paid_session_is_never_crowded_out() {
        let text = paid_text();
        for cols in 12..=120 {
            for in_stack in [true, false] {
                let rows = label_rows(&text, cols, in_stack);
                assert!(rows.iter().flatten().all(|c| usize::from(c.x) < cols));
                let (_, chip) = read(&rows[0]);
                assert!(
                    chip.contains("$12.34"),
                    "no cost at {cols} columns (stack: {in_stack}): {chip:?}"
                );
            }
        }
    }

    #[test]
    fn a_narrow_label_gives_up_the_meter_and_the_mark_before_the_name() {
        let text = LabelText {
            chip: None,
            ..paid_text()
        };
        // Room for everything. Under a preview the title stands for the
        // session: its project is named in the heading above. (Blank
        // cells are not drawn, so the text reads without its spaces.)
        let (line, _) = read(&label_rows(&text, 40, true)[0]);
        assert!(
            line.starts_with("Fixtheloginbug") && !line.contains("hexcode"),
            "{line:?}"
        );
        assert!(line.contains("RC") && line.contains("45%"));
        // Less, and with a cost that has to stay: the mark goes, then the
        // meter; the title is still there in part.
        let (line, chip) = read(&label_rows(&text, 16, true)[0]);
        assert!(line.starts_with('F') && !line.contains("45%"), "{line:?}");
        assert!(chip.contains("$12.34"));
        // What sets it apart from the others of its project comes first;
        // with nothing else to call it, its name does.
        let apart = LabelText {
            lead: "fix".into(),
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&apart, 40, true)[0]);
        assert!(line.starts_with("fix·Fixtheloginbug"), "{line:?}");
        let unnamed = LabelText {
            title: None,
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&unnamed, 40, true)[0]);
        assert!(line.starts_with("hexcode"), "{line:?}");
        // On another machine, with the connection down: said in a word.
        let down = LabelText {
            chip: paid_text().chip,
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&down, 40, true)[0]);
        assert!(
            line.starts_with(" reconnecting Fix") && !line.contains("mac-studio"),
            "{line:?}"
        );
        // One line, narrow: the short form of the cost, and the name.
        let (line, chip) = read(&label_rows(&text, 24, false)[0]);
        assert!(line.starts_with("hexcode"), "{line:?}");
        assert!(chip.contains("$12.34") && !chip.contains("credits"));
    }

    #[test]
    fn a_label_half_as_wide_keeps_the_meter_and_cuts_the_title() {
        // Two previews to a row leave each label eight cells or so.
        let text = LabelText {
            chip: None,
            paid: None,
            ..paid_text()
        };
        for cols in 8..=14 {
            let row = &label_rows(&text, cols, true)[0];
            // Nothing reaches into the place beside it.
            assert!(row.iter().all(|c| usize::from(c.x) < cols));
            let (line, _) = read(row);
            // The mark has gone, the meter has not, and the title is cut
            // short with an ellipsis.
            assert!(line.ends_with("45%") && !line.contains("RC"), "{line:?}");
            assert!(line.starts_with('F') && line.contains('…'), "{line:?}");
        }
        // A full context window is said even in the least room.
        let full = LabelText {
            context: Some(100),
            ..text.clone()
        };
        let (line, _) = read(&label_rows(&full, 8, true)[0]);
        assert!(line.starts_with('F') && line.ends_with("100%"), "{line:?}");
        // With room for a word or two of the title, the mark is back.
        let (line, _) = read(&label_rows(&text, 15, true)[0]);
        assert!(line.contains("RC") && line.ends_with("45%"), "{line:?}");
    }

    #[test]
    fn running_subagents_are_said_where_there_is_room_and_go_first() {
        let text = LabelText {
            chip: None,
            agents: 2,
            ..paid_text()
        };
        for in_stack in [true, false] {
            // Room for everything: after the title, in so many words.
            let (line, _) = read(&label_rows(&text, 100, in_stack)[0]);
            assert!(line.contains("Fixtheloginbug·2agents"), "{line:?}");
            let colored = label_rows(&text, 100, in_stack)[0]
                .iter()
                .filter(|c| c.fg == AGENTS_COLOR)
                .count();
            assert_eq!(colored, "2agents".len());
            // At every width, either all of it is there or none of it,
            // and it never costs the title a letter: the title is cut
            // short only once the count has gone.
            for cols in 12..=120 {
                let rows = label_rows(&text, cols, in_stack);
                assert!(rows.iter().flatten().all(|c| usize::from(c.x) < cols));
                let (line, chip) = read(&rows[0]);
                assert!(chip.contains("$12.34"), "{cols}: {chip:?}");
                let said = line.contains("2agents");
                assert_eq!(said, line.contains("agent"), "{cols}: {line:?}");
                if said {
                    assert!(line.contains("Fixtheloginbug"), "{cols}: {line:?}");
                }
            }
            let (narrow, _) = read(&label_rows(&text, 24, in_stack)[0]);
            assert!(!narrow.contains("agent"), "{narrow:?}");
            // One is not "1 agents", and none is not said at all.
            let one = LabelText {
                agents: 1,
                ..text.clone()
            };
            let (line, _) = read(&label_rows(&one, 100, in_stack)[0]);
            assert!(
                line.contains("·1agent") && !line.contains("agents"),
                "{line:?}"
            );
            let none = LabelText {
                agents: 0,
                ..text.clone()
            };
            let (line, _) = read(&label_rows(&none, 100, in_stack)[0]);
            assert!(!line.contains("agent"), "{line:?}");
        }
    }

    #[test]
    fn a_session_within_its_plan_shows_no_cost() {
        let text = LabelText {
            paid: None,
            ..paid_text()
        };
        for in_stack in [true, false] {
            let (line, chip) = read(&label_rows(&text, 80, in_stack)[0]);
            assert!(chip.is_empty() && !line.contains('$'), "{line:?}");
        }
    }
}

#[cfg(test)]
mod cap_label_tests {
    use super::*;
    use crate::cap::Cap;

    const TITLE: &str = "Fix cart total rounding";

    const LONG: &str =
        "Rework the invoice reconciliation job so that it streams rows instead of loading them";

    /// A label with no cap to say: every kind of label there was before
    /// a cap was ever said.
    fn base() -> LabelText {
        LabelText {
            chip: None,
            name: "storefront".into(),
            lead: String::new(),
            title: Some(TITLE.into()),
            problem: false,
            context: Some(37),
            cap: None,
            details: vec!["Opus 4.5 · high".into(), "Opus 4.5".into()],
            paid: None,
            unsigned: false,
            rc: false,
            agents: 0,
            unread: false,
        }
    }

    fn text() -> LabelText {
        LabelText {
            cap: Some(Cap::Exact(500_000)),
            rc: true,
            ..base()
        }
    }

    fn labels() -> Vec<LabelText> {
        vec![
            base(),
            LabelText {
                title: Some(LONG.into()),
                ..base()
            },
            LabelText {
                title: None,
                ..base()
            },
            LabelText {
                rc: true,
                agents: 3,
                ..base()
            },
            LabelText {
                title: Some(LONG.into()),
                rc: true,
                agents: 12,
                context: Some(93),
                ..base()
            },
            LabelText {
                chip: Some(("mini".into(), None, CHIP_REMOTE)),
                lead: "tree-a shell".into(),
                ..base()
            },
            LabelText {
                chip: Some(("mini".into(), Some("reconnecting"), CHIP_OFFLINE)),
                title: Some("no answer: is it awake?".into()),
                problem: true,
                context: Some(71),
                ..base()
            },
            LabelText {
                paid: Some((" API $1.25 ".into(), " $1.25 ".into())),
                rc: true,
                ..base()
            },
            LabelText {
                paid: Some((" not signed in ".into(), " no login ".into())),
                unsigned: true,
                details: vec!["Opus 4.5".into()],
                ..base()
            },
            LabelText {
                context: None,
                ..base()
            },
            LabelText {
                details: Vec::new(),
                lead: "exited".into(),
                ..base()
            },
            LabelText {
                name: "\u{30b9}\u{30c8}\u{30a2}".into(),
                title: Some("\u{30ab}\u{30fc}\u{30c8}\u{306e}\u{5408}\u{8a08}".into()),
                agents: 1,
                ..base()
            },
        ]
    }

    /// What a label's one row says, its cells in order (blank cells are
    /// not drawn, so it reads without its spaces), and the row itself.
    fn said(text: &LabelText, cols: usize, in_stack: bool) -> (String, Vec<Cell>) {
        let mut row = label_rows(text, cols, in_stack).remove(0);
        row.sort_by_key(|c| c.x);
        assert!(row.iter().all(|c| usize::from(c.x) < cols), "{cols}");
        for pair in row.windows(2) {
            assert_ne!(pair[0].x, pair[1].x, "two cells at column {}", pair[0].x);
        }
        let line = row
            .iter()
            .map(|c| match &c.text {
                CellText::Char(c) => *c,
                _ => ' ',
            })
            .collect();
        (line, row)
    }

    /// The same without its spaces, as `said` gives a line.
    fn close(words: &str) -> String {
        words.chars().filter(|c| *c != ' ').collect()
    }

    /// The name and title of a row: its cells up to the first gap wider
    /// than the one between two words. (What is at the right end of a
    /// label is always further from them than that.)
    fn left_of(row: &[Cell]) -> Vec<Cell> {
        let mut left: Vec<Cell> = Vec::new();
        for cell in row {
            if let Some(last) = left.last() {
                let ends =
                    usize::from(last.x) + 1 + usize::from(last.flags & cell_flags::WIDE != 0);
                if usize::from(cell.x) > ends + 1 {
                    break;
                }
            }
            left.push(cell.clone());
        }
        left
    }

    #[test]
    fn the_cap_is_said_after_the_percentage_and_more_quietly() {
        for in_stack in [false, true] {
            let (line, row) = said(&text(), 90, in_stack);
            assert!(line.ends_with("37%·500k"), "{line:?}");
            // The words end where the label does, a blank between each.
            let last = row.last().map(|c| usize::from(c.x));
            assert_eq!(last, Some(89), "{line:?}");
            let cells = &row[row.len() - 8..];
            assert_eq!(usize::from(cells[0].x), 90 - "37%·500k".chars().count());
            // The percentage in its colour, as it was; what it is of in
            // a quieter one.
            assert!(cells[..3].iter().all(|c| c.fg == TITLE_COLOR));
            assert!(cells[3..].iter().all(|c| c.fg == CAP_COLOR));
        }
        assert_ne!(CAP_COLOR, TITLE_COLOR);
        // Nearly full, the percentage warns as it did; the cap does not.
        let full = LabelText {
            context: Some(93),
            cap: Some(Cap::Exact(1_000_000)),
            ..text()
        };
        let (line, row) = said(&full, 90, false);
        assert!(line.ends_with("93%·1M"), "{line:?}");
        let cells = &row[row.len() - 6..];
        assert!(cells[..3].iter().all(|c| c.fg == METER_FULL));
        assert!(cells[3..].iter().all(|c| c.fg == CAP_COLOR));
        // A cap that was worked out is never said without its mark.
        let about = LabelText {
            cap: Some(Cap::About(970_000)),
            ..text()
        };
        for in_stack in [false, true] {
            for cols in 4..=140 {
                let (line, _) = said(&about, cols, in_stack);
                assert_eq!(
                    line.contains("970k"),
                    line.ends_with("37%·~970k"),
                    "{line:?}"
                );
            }
            assert!(said(&about, 90, in_stack).0.ends_with("37%·~970k"));
        }
        // No cap known, or nothing it would be the cap of: none is said.
        let unknown = LabelText {
            cap: None,
            ..text()
        };
        assert!(said(&unknown, 90, false).0.ends_with("high·37%"));
        let unmeasured = LabelText {
            context: None,
            ..text()
        };
        assert!(!said(&unmeasured, 90, false).0.contains("500k"));
    }

    #[test]
    fn above_a_window_the_effort_goes_first_then_the_model_then_the_cap_and_then_the_title_is_cut()
    {
        let cases = [
            text(),
            LabelText {
                title: Some(LONG.into()),
                ..text()
            },
            LabelText {
                agents: 3,
                ..text()
            },
            LabelText {
                rc: false,
                cap: Some(Cap::About(970_000)),
                ..text()
            },
            LabelText {
                chip: Some(("mini".into(), None, CHIP_REMOTE)),
                paid: Some((" API $1.25 ".into(), " $1.25 ".into())),
                ..text()
            },
            LabelText {
                title: None,
                ..text()
            },
        ];
        for case in cases {
            let cap = close(&case.cap_words().unwrap());
            let whole = close(&match &case.title {
                Some(title) => format!("{} · {title}", case.name),
                None => case.name.clone(),
            });
            // The same label with no model, effort or cap to say: what
            // the name and title have when nothing competes with them.
            // (And with no subagents to count, which are said after the
            // title where there is room to spare, and are the first
            // thing of all to go.)
            let bare = LabelText {
                cap: None,
                details: Vec::new(),
                ..case.clone()
            };
            let alone = LabelText {
                agents: 0,
                ..bare.clone()
            };
            // Each of the three, once gone, stays gone as room shrinks.
            let (mut effort_gone, mut model_gone, mut cap_gone) = (false, false, false);
            let mut seen = [false; 4];
            for cols in (1..=200).rev() {
                let (line, row) = said(&case, cols, false);
                let effort = line.contains("Opus4.5·high");
                let model = line.contains("Opus4.5");
                let capped = line.contains(&cap);
                let what = format!("{cols} columns: {line:?}");
                // In that order: no effort without the model, no model
                // without the cap, and none of the three beside a title
                // that has been cut.
                assert!(!effort || model, "{what}");
                assert!(!model || capped, "{what}");
                assert!(!capped || line.contains(&whole), "{what}");
                assert!(!(effort && effort_gone), "the effort is back at {what}");
                assert!(!(model && model_gone), "the model is back at {what}");
                assert!(!(capped && cap_gone), "the cap is back at {what}");
                (effort_gone, model_gone, cap_gone) = (
                    effort_gone | !effort,
                    model_gone | !model,
                    cap_gone | !capped,
                );
                // The cap takes nothing from the name and title: they
                // are, cell for cell, what they are with nothing at
                // their side but the percentage.
                let (plain, plain_row) = said(&bare, cols, false);
                if capped {
                    let kept = left_of(&said(&alone, cols, false).1);
                    let left = left_of(&row);
                    assert!(
                        left.len() >= kept.len() && left[..kept.len()] == kept[..],
                        "{what}"
                    );
                }
                // The percentage is there wherever it was before any of
                // this, straight before the cap where there is one.
                assert_eq!(line.contains("37%"), plain.contains("37%"), "{what}");
                if capped {
                    assert!(line.ends_with(&format!("37%{cap}")), "{what}");
                } else if line.contains("37%") {
                    assert!(line.ends_with("37%"), "{what}");
                    // With the cap gone there is only the title left to
                    // cut: the label is the bare one.
                    assert_eq!(row, plain_row, "{what}");
                }
                seen[usize::from(effort) + usize::from(model) + usize::from(capped)] = true;
            }
            // (Every stage was met with on the way down.)
            assert_eq!(seen, [true; 4], "{:?}", case.title);
        }
    }

    #[test]
    fn under_a_preview_the_cap_is_said_only_where_nothing_makes_way_for_it() {
        let busy = LabelText {
            agents: 3,
            ..text()
        };
        let long = LabelText {
            title: Some(LONG.into()),
            ..text()
        };
        for capped in [text(), busy, long] {
            let plain = LabelText {
                cap: None,
                ..capped.clone()
            };
            let mut shown = 0;
            for cols in (4..=140).rev() {
                let (with, row) = said(&capped, cols, true);
                let (without, bare) = said(&plain, cols, true);
                let what = format!("{cols} columns: {with:?}");
                if !with.contains("·500k") {
                    // Without it, the label is the one there was before
                    // caps were said at all, cell for cell.
                    assert_eq!(row, bare, "{what}");
                    continue;
                }
                shown += 1;
                assert!(with.ends_with("37%·500k"), "{what}");
                // Nothing at the right has made way for it, nor the
                // count of subagents where that was said.
                for kept in ["RC", "3agents"] {
                    assert_eq!(with.contains(kept), without.contains(kept), "{what}");
                }
                // And the title keeps a fair length beside it: all of
                // it, or the fourteen cells a cut one is left.
                let cells = left_of(&row).len();
                assert!(
                    cells >= left_of(&bare).len().min(CAP_LEAVES),
                    "{cells} cells of title at {what}"
                );
            }
            assert!(shown > 0);
        }
        // An ordinary preview has room for it beside a short title, and
        // a narrow one has not.
        assert!(said(&text(), 40, true).0.ends_with("RC37%·500k"));
        let narrow = said(&text(), 20, true).0;
        assert!(
            narrow.ends_with("RC37%") && !narrow.contains("500k"),
            "{narrow:?}"
        );
    }

    #[test]
    fn a_label_with_no_cap_to_say_is_cell_for_cell_what_it_was_before_caps_were_said() {
        // Every cell of labels of every kind, at every width, above a
        // window and under a preview, as one number: the number they came
        // to in the version before a cap was ever said. (A change to how
        // labels are drawn changes it, and is then to be made with that
        // in mind; this is here so that the cap is never what changes a
        // label that has none.)
        const AS_IT_WAS: u64 = 0xbb03_c46c_954d_390e;
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for text in labels() {
            for in_stack in [false, true] {
                for cols in 1..=170usize {
                    for mut row in label_rows(&text, cols, in_stack) {
                        row.sort_by_key(|cell| cell.x);
                        eat(&[0xff]);
                        for cell in row {
                            eat(format!("{cell:?}").as_bytes());
                        }
                    }
                }
            }
        }
        assert_eq!(hash, AS_IT_WAS, "{hash:#018x}");
    }
}
