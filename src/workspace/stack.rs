//! The side stack: which session is where in it, scrolling it, and
//! dragging a session to another place in it.
//!
//! `arrange` puts it in order, whenever what is in it changes: sessions
//! under their projects, projects under their machines (see `sections`),
//! and a heading for each (see `headings`). A stack too tall for the
//! window is scrolled: it follows the active session, fades at its edges,
//! and has a marker there for those out of sight that wait or work.
//! Where an entry rests in the window is `entry_home`, which has the
//! scrolling in it.
//!
//! A preview held and moved is dragged within its own section, and its
//! project goes with it past the others. (How fast the stack scrolls
//! under one held at its edge, and how long the line at its side stays,
//! are said here with the rest; it is `render` that goes by them.)

use super::*;

/// Where an entry of the stack is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    /// The section it is in: 0 is this Mac's part (see `sections`).
    pub(super) section: usize,
    /// The topmost heading that is its own: its project's, or its
    /// machine's where its project is the first under that.
    pub(super) heading: usize,
    /// It is in the first row under its project's heading.
    pub(super) first: bool,
}

/// A press on a stack entry that has not been let go.
#[derive(Clone, Copy, Debug)]
pub(super) struct StackDrag {
    pub(super) id: SessionId,
    /// Where it was pressed, and how far that was from the entry's centre.
    pub(super) from: Vec2,
    pub(super) grab: Vec2,
    /// The pointer has gone far enough for this to be a drag, not a click.
    pub(super) moved: bool,
}

/// The scrolling of a stack that is taller than what can be seen of it.
pub(super) struct StackScroll {
    /// How far down it has been scrolled, in pixels.
    pub(super) offset: f32,
    /// The active session the stack was last scrolled to show: when
    /// another becomes active, by whatever means, it is shown in turn.
    pub(super) followed: Option<SessionId>,
    /// Whether the active session was in full view when last looked: if
    /// so it is kept there when the stack is rearranged.
    pub(super) shown: bool,
    /// The strips its rows fade away under at the top and the bottom, and
    /// the markers there for sessions out of sight that have something to
    /// say.
    pub(super) fades: [TileGpu; 2],
    pub(super) marks: [EdgeMark; 2],
    /// The line that shows how far down it is, and when it last moved.
    pub(super) bar: TileGpu,
    pub(super) moved: Option<Instant>,
}

/// A marker at the top or bottom edge of a scrolled stack: how many of the
/// sessions out of sight beyond it are waiting for an answer, and how many
/// are working.
#[derive(Default)]
pub(super) struct EdgeMark {
    pub(super) waiting: usize,
    pub(super) working: usize,
    pub(super) label: Option<Label>,
}

/// The glows of the stack, as marker text: waiting for an answer, working.
pub(super) const WAITING_COLOR: [u8; 3] = [0x4c, 0xe0, 0x82];
const WORKING_COLOR: [u8; 3] = [0xf0, 0xa8, 0x4a];
/// How much of an edge the rows of a scrolled stack fade away under, in
/// points, where there are more beyond it.
const FADE_HEIGHT: f32 = 16.0;
/// A session is brought this far inside the edges when the stack scrolls
/// to show it, in points: clear of the fade and of a marker.
const REVEAL_MARGIN: f32 = 24.0;

/// A preview dragged within this of an edge scrolls the stack, in points,
/// at up to this many points a second.
pub(super) const DRAG_SCROLL_ZONE: f32 = 36.0;
pub(super) const DRAG_SCROLL_SPEED: f32 = 420.0;
/// How long the line that shows the stack's place stays after it last
/// scrolled, and how long it takes to fade.
pub(super) const BAR_STAYS: Duration = Duration::from_millis(700);
pub(super) const BAR_FADES: Duration = Duration::from_millis(300);

/// The cells of a marker at an edge of the stack, `cols` wide at most: an
/// arrow and the numbers waiting and working, in their colours, on a chip.
/// The words go when there is no room for them.
pub(super) fn edge_mark_cells(up: bool, waiting: usize, working: usize, cols: usize) -> Vec<Cell> {
    let arrow = if up { "↑" } else { "↓" };
    let parts = |words: bool| {
        let mut parts: Vec<(String, [u8; 3])> = Vec::new();
        for (count, word, color) in [
            (waiting, "waiting", WAITING_COLOR),
            (working, "working", WORKING_COLOR),
        ] {
            if count == 0 {
                continue;
            }
            match parts.len() {
                0 => parts.push((format!(" {arrow} "), color)),
                _ => parts.push((" · ".to_owned(), TITLE_COLOR)),
            }
            let text = if words {
                format!("{count} {word}")
            } else {
                count.to_string()
            };
            parts.push((text, color));
        }
        parts.push((" ".to_owned(), TITLE_COLOR));
        parts
    };
    let width = |parts: &[(String, [u8; 3])]| -> usize {
        parts.iter().map(|(text, _)| text.chars().count()).sum()
    };
    let mut chosen = parts(true);
    if width(&chosen) > cols {
        chosen = parts(false);
    }
    let mut cells = Vec::new();
    let mut x = 0;
    for (text, color) in &chosen {
        for c in text.chars() {
            if x >= cols {
                break;
            }
            cells.push(Cell {
                x: x as u16,
                text: if c == ' ' {
                    CellText::None
                } else {
                    CellText::Char(c)
                },
                fg: *color,
                bg: Some(TAG_FACE),
                flags: cell_flags::BOLD,
                underline: UnderlineStyle::None,
                underline_color: *color,
            });
            x += 1;
        }
    }
    cells
}

/// Where a preview rests in the side stack, given where its centre is.
pub(super) fn stack_home(layout: &Layout, (x, y): (f32, f32), dim: f32) -> Pose {
    Pose {
        x,
        y,
        z: 0.0,
        scale: layout.stack_scale,
        dim,
    }
}

impl Workspace {
    /// Put the stack in order and work out where everything in it goes.
    /// Sessions of one project are kept together under its heading, and
    /// projects are in the order of their first sessions: this Mac's
    /// first, then each other machine's under a heading of that machine's
    /// (see `sections`). Within that, the order is whatever it was.
    pub(super) fn arrange(&mut self) {
        // The entry being dragged takes its project with it: its place
        // decides where the project goes, not the place of the first one.
        let lead = self.drag.filter(|d| d.moved).map(|d| d.id);
        // The machines may be listed otherwise since, whatever it is that
        // has the stack put in order now: sessions on one that has
        // another name there are called by it, before what it was called
        // is forgotten. What order the stack is in is remembered, and it
        // may be another now.
        self.follow_listed();
        if self.listed != self.options.config.machines {
            self.listed.clone_from(&self.options.config.machines);
            self.state_dirty |= !self.slots.is_empty();
        }
        self.learn_spellings();
        let entries: Vec<(SessionId, ProjectKey)> = self
            .stack
            .iter()
            .filter_map(|&id| Some((id, self.spelled(self.slot(id)?))))
            .collect();
        let groups = sections::grouped(entries, lead, &self.listed);
        self.stack = groups
            .iter()
            .flat_map(|group| group.members.iter().copied())
            .collect();
        // Two projects of the same name on one machine are told apart by
        // the folders they are in.
        let name = |key: &ProjectKey| {
            let same = |depth: usize| {
                groups
                    .iter()
                    .filter(|other| {
                        other.key.machine == key.machine && other.key.name(depth) == key.name(depth)
                    })
                    .count()
            };
            let depth = (1..4).find(|&depth| same(depth) == 1).unwrap_or(4);
            key.name(depth)
        };
        // The headings, top first: one for each project, and before the
        // first project of another machine that machine's own, which is a
        // line with no previews under it. The machines' lines say how
        // many sessions they have alike: in words, when every one of
        // them has the room.
        let (rows, placed) = sections::rows(&groups);
        self.placed = placed;
        let cols = self.machine_cols();
        let roomy = rows.iter().all(|row| match &row.key {
            HeadingKey::Project(_) => true,
            HeadingKey::Machine(machine) => {
                sections::has_words(&machine.name, row.sessions.len(), cols)
            }
        });
        let sizes: Vec<usize> = rows.iter().map(|row| row.previews).collect();
        let lines: Vec<(HeadingKey, HeadingText, Vec<SessionId>)> = rows
            .into_iter()
            .map(|row| {
                let text = match &row.key {
                    HeadingKey::Project(key) => HeadingText::Project(name(key)),
                    HeadingKey::Machine(machine) => HeadingText::Machine {
                        name: machine.name.clone(),
                        sessions: row.sessions.len(),
                        down: self.any_down(&row.sessions),
                        delay: self.delay_of(&row.sessions),
                        words: roomy,
                    },
                };
                (row.key, text, row.sessions)
            })
            .collect();
        self.rows = self.layout.stack_rows(&sizes);
        self.layout.stack_scale = self.rows.scale;
        // (Two to a row, both of the first two are in the first row.)
        let columns = self.rows.columns.max(1);
        let mut at = 0;
        for group in &groups {
            for member in 0..group.members.len() {
                self.placed[at + member].first = member < columns;
            }
            at += group.members.len();
        }
        // The stack stays scrolled as far as it was, if it still goes that
        // far, and goes on showing the active session if it did. (While an
        // entry is being dragged, the stack is left where the hand has it.)
        self.scroll.offset = self.scroll.offset.clamp(0.0, self.rows.overflow());
        let active = self
            .active
            .and_then(|active| self.stack.iter().position(|&id| id == active));
        if self.scroll.shown
            && lead.is_none()
            && let Some(offset) = active.and_then(|at| self.offset_showing(at))
        {
            self.scroll.offset = offset;
        }
        let scrolled = self.scroll.offset;

        // Headings that are still wanted keep their place and their
        // picture; new ones appear where they belong.
        let mut old = std::mem::take(&mut self.headings);
        let rest = |y: f32| Pose {
            x: 0.0,
            y,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        };
        for ((key, text, sessions), &y) in lines.into_iter().zip(&self.rows.headings) {
            let y = y - scrolled;
            let heading = match old.iter().position(|heading| heading.key == key) {
                Some(at) => {
                    let mut heading = old.swap_remove(at);
                    heading.y.set_target(rest(y));
                    heading.text = text;
                    heading.sessions = sessions;
                    heading
                }
                None => Heading {
                    key,
                    text,
                    label: None,
                    star: self.scene.create_button(&self.gpu),
                    add: self.scene.create_button(&self.gpu),
                    sessions,
                    line: None,
                    y: Motion::at(rest(y)),
                },
            };
            self.headings.push(heading);
        }
    }

    /// The first and the last place in the stack of the section an
    /// entry is in: the places it can be dragged to.
    fn section_span(&self, id: SessionId) -> Option<(usize, usize)> {
        let at = self.stack.iter().position(|&entry| entry == id)?;
        let sections: Vec<usize> = self.placed.iter().map(|placed| placed.section).collect();
        sections::span(&sections, *sections.get(at)?)
    }

    /// Sessions opened on a machine before it was given another name in
    /// the settings are called by the name it has now, wherever the
    /// name was changed: in the settings panel, or in the file. So is
    /// what a session that is being started again is to come back as.
    pub(super) fn follow_listed(&mut self) {
        let (was, listed) = (&self.listed, &self.options.config.machines);
        let mut hosts: Vec<String> = Vec::new();
        for slot in &mut self.slots {
            let to_come = slot
                .restart
                .as_mut()
                .map(|restart| &mut restart.saved.launch);
            for launch in std::iter::once(&mut slot.launch).chain(to_come) {
                if let Launch::Remote { machine, .. } = launch
                    && let Some(name) = sections::called_now(machine, was, listed)
                {
                    machine.name = name.to_owned();
                    hosts.push(machine.host.clone());
                }
            }
        }
        if hosts.is_empty() {
            return;
        }
        // (Its figures are heard again under the new name.)
        for host in &hosts {
            self.usage.forget(host);
        }
        for slot in &mut self.slots {
            slot.reported = false;
        }
        self.state_dirty = true;
    }

    /// Where a stack entry's preview rests in the window, with the stack
    /// scrolled as it is.
    pub(super) fn entry_home(&self, index: usize) -> Option<(f32, f32)> {
        let (x, y) = *self.rows.entries.get(index)?;
        Some((x, y - self.scroll.offset))
    }

    /// The rows of the window the stack is kept to, while it is too tall
    /// to be seen whole.
    pub(super) fn stack_clip(&self) -> Option<(f32, f32)> {
        (self.rows.overflow() > 0.0).then_some(self.rows.view)
    }

    /// How far the glow of a preview in the stack reaches: less where two
    /// are side by side, so that neither glows over the other.
    pub(super) fn stack_glow(&self) -> f32 {
        if self.rows.columns > 1 {
            self.layout.pair_gap
        } else {
            30.0 * self.scale
        }
    }

    /// Whether anything of a preview at `pose` can be seen in the stack:
    /// the preview, its glow or its label.
    pub(super) fn stack_shows(&self, pose: Pose) -> bool {
        let Some((top, bottom)) = self.stack_clip() else {
            return true;
        };
        let l = &self.layout;
        let half = l.tile.1 * pose.scale / 2.0;
        let under = self.stack_glow().max(l.label_gap + l.stack_label_h);
        pose.y + half + under > top && pose.y - half - self.stack_glow() < bottom
    }

    /// Whether a session's preview is out of sight: scrolled out of the
    /// stack, with no window of its own up or on its way. Nothing of such
    /// a session is drawn, so nothing of it need be kept up to date.
    pub(super) fn out_of_sight(&self, slot: &Slot) -> bool {
        slot.pane.is_none()
            && self.column_of(slot.session.id).is_none()
            && !self.stack_shows(slot.motion.pose())
    }

    /// Whether a point is where the stack can be seen and pointed at.
    pub(super) fn in_stack_view(&self, y: f32) -> bool {
        self.stack_clip()
            .is_none_or(|(top, bottom)| y >= top && y < bottom)
    }

    /// What must be seen of a stack entry for it to be in full view, top
    /// and bottom, before any scrolling: its preview and its label, and
    /// its project's heading if it is in the first row under it (and its
    /// machine's, if its project is the first under that).
    fn entry_span(&self, index: usize) -> Option<(f32, f32)> {
        let (_, y) = *self.rows.entries.get(index)?;
        let l = &self.layout;
        let half = l.tile.1 * self.rows.scale / 2.0;
        let heading = match self.placed.get(index) {
            Some(placed) if placed.first => self.rows.headings.get(placed.heading),
            _ => None,
        };
        let top = heading.map_or(y - half, |at| at - l.heading_h / 2.0);
        Some((top, y + half + l.label_gap + l.stack_label_h))
    }

    /// How far the stack has to be scrolled for an entry to be in full
    /// view, clear of the fades at its edges: the nearest such place to
    /// where it is now.
    fn offset_showing(&self, index: usize) -> Option<f32> {
        let (top, bottom) = self.entry_span(index)?;
        let (view_top, view_bottom) = self.rows.view;
        let margin = (REVEAL_MARGIN * self.scale).round();
        // No further than leaves its top in view, and no less far than
        // brings its bottom in. Too tall for both, it shows its top.
        let most = top - view_top - margin;
        let least = (bottom - view_bottom + margin).min(most);
        let offset = self.scroll.offset.clamp(least, most);
        Some(offset.clamp(0.0, self.rows.overflow()))
    }

    /// Whether the active session is in full view in the stack.
    pub(super) fn active_shown(&self) -> bool {
        self.active
            .and_then(|active| self.stack.iter().position(|&id| id == active))
            .and_then(|at| self.offset_showing(at))
            .is_none_or(|offset| (offset - self.scroll.offset).abs() < 0.5)
    }

    /// Scroll the stack to `offset`, or as near as it goes. With `at_once`
    /// everything in it moves there with the fingers; otherwise it slides
    /// there. Returns whether it moved.
    pub(super) fn scroll_stack_to(&mut self, offset: f32, at_once: bool) -> bool {
        let offset = offset.clamp(0.0, self.rows.overflow());
        let by = offset - self.scroll.offset;
        if by == 0.0 {
            return false;
        }
        self.scroll.offset = offset;
        self.scroll.moved = Some(Instant::now());
        if at_once {
            for slot in &mut self.slots {
                slot.motion.shift(-by);
            }
            for heading in &mut self.headings {
                heading.y.shift(-by);
            }
        }
        true
    }

    /// Scroll the stack the least distance that brings a session into
    /// full view.
    pub(super) fn reveal(&mut self, id: SessionId) {
        let at = self.stack.iter().position(|&entry| entry == id);
        if let Some(offset) = at.and_then(|at| self.offset_showing(at)) {
            self.scroll_stack_to(offset, false);
        }
    }

    /// How far the stack may be scrolled while an entry is dragged: to
    /// where the first place of its section is in full view, its headings
    /// with it, and to where the last is.
    pub(super) fn drag_scroll_bounds(&self, id: SessionId) -> Option<(f32, f32)> {
        let (first, last) = self.section_span(id)?;
        let (top, _) = self.entry_span(first)?;
        let (_, bottom) = self.entry_span(last)?;
        let margin = (REVEAL_MARGIN * self.scale).round();
        Some(sections::scroll_bounds(top, bottom, self.rows.view, margin))
    }

    /// Where the entry being dragged is held: with the pointer, within
    /// its section of the stack and what can be seen of it.
    pub(super) fn held_at(&self, drag: StackDrag) -> Vec2 {
        let at = self.mouse - drag.grab;
        let entries = &self.rows.entries;
        // (No further up or down than its own section goes: it is not
        // held over another machine's line or previews, where it cannot
        // be put, unless its section is out of sight altogether. At the
        // ends of the whole stack it goes half a preview past the last
        // place, as it always did.)
        let Some(ends) = entries.len().checked_sub(1) else {
            return at;
        };
        let (from, to) = self.section_span(drag.id).unwrap_or((0, ends));
        let (Some(&first), Some(&last)) = (entries.get(from), entries.get(to)) else {
            return at;
        };
        let scrolled = self.scroll.offset;
        // (Its label is kept in sight too: that is not cut off at the
        // edge as the others are, and must not lie over the button.)
        let (top, bottom) = sections::held_between(
            (first.1 - scrolled, from == 0),
            (last.1 - scrolled, to == ends),
            self.layout.preview_h() / 2.0,
            self.stack_clip(),
            self.layout.label_gap + self.layout.stack_label_h,
        );
        // From side to side it goes only as far as there are places.
        let (left, right) = entries
            .iter()
            .fold((first.0, first.0), |(l, r), at| (l.min(at.0), r.max(at.0)));
        Vec2::new(at.x.clamp(left, right), at.y.clamp(top, bottom))
    }

    /// The button under the stack that opens the new-session panel.
    pub(super) fn new_button_params(&self) -> TileParams {
        let l = &self.layout;
        let (x, y) = l.button_center(self.rows.end);
        let pointed = self.hover == Hover::NewButton;
        TileParams {
            radius: 8.0 * self.scale,
            border_color: [1.0, 1.0, 1.0, if pointed { 0.34 } else { 0.16 }],
            border_width: self.scale.max(1.0),
            icon: Icon::Plus,
            fill: [1.0, 1.0, 1.0, if pointed { 0.14 } else { 0.05 }],
            ..TileParams::plain(Vec3::new(x, y, 0.0), Vec2::new(l.preview_w, l.button_h))
        }
    }

    /// Which edge of a scrolled stack an entry is out of sight beyond: the
    /// top (0) or the bottom (1). An entry counts as in sight while half
    /// of its preview is.
    fn edge_beyond(&self, index: usize) -> Option<usize> {
        let (top, bottom) = self.stack_clip()?;
        let (_, y) = self.entry_home(index)?;
        if y < top {
            Some(0)
        } else if y >= bottom {
            Some(1)
        } else {
            None
        }
    }

    /// The entries of the stack beyond one of its edges that are waiting
    /// for an answer (0) or working (1), with which of the two.
    fn beyond_edge(&self, edge: usize, now: Instant) -> Vec<(usize, u8)> {
        (0..self.stack.len())
            .filter(|&index| self.edge_beyond(index) == Some(edge))
            .filter_map(|index| {
                let rank = self.slot(self.stack[index])?.rank(now);
                (rank < 2).then_some((index, rank))
            })
            .collect()
    }

    /// Count what the markers at the edges of the stack have to say.
    pub(super) fn count_edge_marks(&mut self, now: Instant) {
        for edge in 0..self.scroll.marks.len() {
            let beyond = self.beyond_edge(edge, now);
            let waiting = beyond.iter().filter(|(_, rank)| *rank == 0).count();
            let mark = &mut self.scroll.marks[edge];
            mark.waiting = waiting;
            mark.working = beyond.len() - waiting;
        }
    }

    /// Scroll to the nearest session beyond an edge of the stack that has
    /// something to say: one that is waiting, if any is.
    pub(super) fn show_beyond(&mut self, edge: usize) {
        let beyond = self.beyond_edge(edge, Instant::now());
        let nearest = |rank: u8| {
            let mut of = beyond.iter().filter(|at| at.1 == rank).map(|at| at.0);
            if edge == 0 { of.next_back() } else { of.next() }
        };
        if let Some(offset) = nearest(0)
            .or_else(|| nearest(1))
            .and_then(|index| self.offset_showing(index))
        {
            self.scroll_stack_to(offset, false);
        }
    }

    /// The marker at the top (0) or bottom (1) edge of a scrolled stack,
    /// if sessions out of sight beyond it are waiting or working: a small
    /// chip that says how many, and scrolls to them when clicked.
    pub(super) fn edge_mark_params(&self, edge: usize) -> Option<(&Label, TileParams)> {
        let (top, bottom) = self.stack_clip()?;
        let mark = self.scroll.marks.get(edge)?;
        if mark.waiting + mark.working == 0 {
            return None;
        }
        let label = mark.label.as_ref()?;
        let l = &self.layout;
        let size =
            Vec2::new(label.surface.width() as f32, label.surface.height() as f32) * l.label_scale;
        let inset = (5.0 * self.scale).round() + size.y / 2.0;
        let y = if edge == 0 {
            top + inset
        } else {
            bottom - inset
        };
        let pointed = self.hover == Hover::EdgeMark(edge);
        Some((
            label,
            TileParams {
                radius: size.y / 2.0,
                border_color: [1.0, 1.0, 1.0, if pointed { 0.45 } else { 0.16 }],
                border_width: self.scale.max(1.0),
                glow_radius: 8.0 * self.scale,
                shadow: 0.8,
                dim: if pointed { 0.0 } else { 0.12 },
                ..TileParams::plain(Vec2::new(l.stack_x, y).round().extend(0.0), size)
            },
        ))
    }

    /// The strip at the top (0) or bottom (1) edge of a scrolled stack
    /// that its rows fade away under, where there are more beyond: the
    /// background's colour, whole at the edge and gone a little way in.
    pub(super) fn fade_params(&self, edge: usize) -> Option<TileParams> {
        let (top, bottom) = self.stack_clip()?;
        let height = (FADE_HEIGHT * self.scale).round();
        let scrolled = self.scroll.offset;
        let beyond = if edge == 0 {
            scrolled
        } else {
            self.rows.overflow() - scrolled
        };
        if beyond <= 0.0 {
            return None;
        }
        // As wide as anything in the stack reaches, glows included.
        let l = &self.layout;
        let width = l.preview_left + l.preview_w + 30.0 * self.scale;
        let y = if edge == 0 {
            top + height / 2.0
        } else {
            bottom - height / 2.0
        };
        let [r, g, b] = BACKGROUND.map(|c| f32::from(c) / 255.0);
        Some(TileParams {
            icon: if edge == 0 {
                Icon::FadeDown
            } else {
                Icon::FadeUp
            },
            // It comes in as the first rows go under it.
            fill: [r, g, b, (beyond / height).min(1.0)],
            ..TileParams::plain(Vec3::new(width / 2.0, y, 0.0), Vec2::new(width, height))
        })
    }

    /// The line at the left of a scrolled stack that shows how far down
    /// it is. It is there while the stack scrolls and fades soon after;
    /// `strength` is how much of it is left.
    pub(super) fn scroll_bar_params(&self, strength: f32) -> Option<TileParams> {
        let (top, bottom) = self.stack_clip()?;
        let (view, over) = (bottom - top, self.rows.overflow());
        let s = self.scale;
        let length = (view * view / self.rows.content.max(1.0)).max(16.0 * s);
        let y = top + (view - length).max(0.0) * (self.scroll.offset / over) + length / 2.0;
        let width = (2.0 * s).round().max(1.0);
        Some(TileParams {
            radius: width / 2.0,
            icon: Icon::Blank,
            fill: [1.0, 1.0, 1.0, 0.34 * strength],
            ..TileParams::plain(
                Vec3::new((5.0 * s).round(), y.round(), 0.0),
                Vec2::new(width, length.round()),
            )
        })
    }

    /// Let go of a stack entry being dragged; it stays where it now is.
    /// Returns what was held, if anything was.
    pub(super) fn drop_dragged(&mut self) -> Option<StackDrag> {
        let drag = self.drag.take()?;
        if drag.moved {
            self.state_dirty = true;
            // (The order is the user's own now.)
            self.saved_order.clear();
            // Entries are still sliding into place under the pointer.
            self.last_swap = Some(Instant::now());
            // Wherever it has come to rest, it is in sight.
            self.reveal(drag.id);
        }
        Some(drag)
    }

    /// Put the entry being dragged at the place in the stack nearest to
    /// where it is held, of the places in its own section.
    pub(super) fn place_dragged(&mut self, drag: StackDrag) {
        // Two to a row, the nearest place may be to the side: the order
        // is the one the sessions always have, along each row in turn.
        let held = self.held_at(drag);
        let distance = |i: usize| {
            self.entry_home(i)
                .map_or(f32::MAX, |(x, y)| held.distance(Vec2::new(x, y)))
        };
        let Some(from) = self.stack.iter().position(|&s| s == drag.id) else {
            return;
        };
        // (Of the places in its own section: a project stays on its
        // machine, and among that machine's.)
        let sections: Vec<usize> = self.placed.iter().map(|placed| placed.section).collect();
        let Some(to) = sections::nearest_allowed(&sections, from, distance) else {
            return;
        };
        if to == from || to >= self.stack.len() {
            return;
        }
        let project = |id: SessionId| self.slot(id).map(|slot| self.project_of(slot));
        let key = project(drag.id);
        let own: Vec<bool> = self.stack.iter().map(|&id| project(id) == key).collect();
        if own[to] {
            // Among its own project's sessions: it takes that place.
            let id = self.stack.remove(from);
            self.stack.insert(to, id);
        } else {
            // Past another project: the whole of its own comes along, in
            // the order it was in when picked up (on the way out it went
            // by the others of its own, which is not a reordering).
            let before = to + usize::from(to > from);
            let at = own[..before].iter().filter(|own| !**own).count();
            let (mut members, mut others) = (Vec::new(), Vec::new());
            for (&id, &own) in self.stack.iter().zip(&own) {
                if own { &mut members } else { &mut others }.push(id);
            }
            let was = |id: &SessionId| self.drag_order.iter().position(|other| other == id);
            members.sort_by_key(|id| was(id).unwrap_or(usize::MAX));
            others.splice(at..at, members);
            if others == self.stack {
                return;
            }
            self.stack = others;
        }
        self.arrange();
    }

    /// How the stack is laid out and scrolled, for diagnostics: distances
    /// in points, and the sessions that can be seen in it.
    pub(super) fn describe_stack(&self) -> String {
        let (rows, s) = (&self.rows, self.scale);
        let share = rows.scale / self.layout.stack_scale_full;
        let stage = match (rows.columns, rows.overflow() > 0.0) {
            (2, false) => "two columns",
            (2, true) => "two columns scrolling",
            (_, true) => "one column scrolling",
            (_, false) if share < 1.0 => "one column shrunk",
            (_, false) => "one column full",
        };
        let in_view: Vec<String> = (0..self.stack.len())
            .filter(|&index| self.edge_beyond(index).is_none())
            .map(|index| self.stack[index].to_string())
            .collect();
        let marks: Vec<String> = self
            .scroll
            .marks
            .iter()
            .map(|mark| format!("{}+{}", mark.waiting, mark.working))
            .collect();
        format!(
            "stack: stage={stage:?} scale={share:.2} scroll={:.1} of {:.1} content={:.1} viewport={:.1} in_view={} beyond(waiting+working)={}",
            self.scroll.offset / s,
            rows.overflow() / s,
            rows.content / s,
            (rows.view.1 - rows.view.0) / s,
            in_view.join(","),
            marks.join("/"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_marker_says_who_is_out_of_sight_in_the_room_it_has() {
        let text = |cells: &[Cell]| -> String {
            cells
                .iter()
                .map(|c| match &c.text {
                    CellText::Char(c) => *c,
                    _ => ' ',
                })
                .collect()
        };
        // Both kinds, in words, each in its own colour.
        let cells = edge_mark_cells(false, 2, 1, 30);
        assert_eq!(text(&cells), " ↓ 2 waiting · 1 working ");
        let color = |c: char| cells.iter().find(|cell| cell.text == CellText::Char(c));
        assert_eq!(color('2').map(|c| c.fg), Some(WAITING_COLOR));
        assert_eq!(color('1').map(|c| c.fg), Some(WORKING_COLOR));
        // In a narrow column the colours say it, with the numbers.
        assert_eq!(text(&edge_mark_cells(false, 2, 1, 17)), " ↓ 2 · 1 ");
        // Only what there is: one kind, at the top.
        assert_eq!(text(&edge_mark_cells(true, 3, 0, 17)), " ↑ 3 waiting ");
        let cells = edge_mark_cells(true, 0, 12, 17);
        assert_eq!(text(&cells), " ↑ 12 working ");
        assert!(
            cells
                .iter()
                .all(|c| c.fg == WORKING_COLOR || c.fg == TITLE_COLOR)
        );
        // Never wider than it may be.
        for cols in 0..30 {
            assert!(edge_mark_cells(false, 120, 45, cols).len() <= cols);
        }
    }
}
