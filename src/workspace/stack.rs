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
        let places = |w: &Self| {
            (
                w.rows.headings.clone(),
                w.rows.spans.clone(),
                w.scroll.offset,
            )
        };
        let before = places(self);
        let keys: Vec<HeadingKey> = self.headings.iter().map(|h| h.key.clone()).collect();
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
            // (Beside the first project of a machine, it is under that machine's line
            // as much as that is.)
            let own = self.placed.get(at).map(|placed| placed.heading);
            let is_right = own
                .and_then(|own| self.rows.spans.get(own))
                .is_some_and(|(left, _)| *left > self.layout.preview_left);
            if is_right && at > 0 {
                self.placed[at].heading = self.placed[at - 1].heading;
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
        let rest = |x: f32, y: f32| Pose {
            x,
            y,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        };
        let at = self.rows.headings.iter().zip(&self.rows.spans);
        for ((key, text, sessions), (&y, &(x, _))) in lines.into_iter().zip(at) {
            let y = y - scrolled;
            let heading = match old.iter().position(|heading| heading.key == key) {
                Some(at) => {
                    let mut heading = old.swap_remove(at);
                    heading.place.set_target(rest(x, y));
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
                    place: Motion::at(rest(x, y)),
                },
            };
            self.headings.push(heading);
        }
        if before != places(self)
            || !keys
                .iter()
                .eq(self.headings.iter().map(|heading| &heading.key))
        {
            self.aim.stirred();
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
        self.usage_again();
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
        let label = l.label_gap + l.stack_label_h + self.mark_reach().1;
        let under = self.stack_glow().max(label);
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
                heading.place.shift(-by);
            }
        }
        true
    }

    /// Scroll the stack the least distance that brings a session into
    /// full view.
    pub(super) fn reveal(&mut self, id: SessionId) {
        let at = self.stack.iter().position(|&entry| entry == id);
        if let Some(offset) = at.and_then(|at| self.offset_showing(at))
            && self.scroll_stack_to(offset, false)
        {
            // (Not by the user's fingers: see `mouse::Aim`.)
            self.aim.stirred();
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
            && self.scroll_stack_to(offset, false)
        {
            self.aim.stirred();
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
        let (was, off, scrolled) = (self.stack.clone(), distance(from), self.scroll.offset);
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
        // Two to a row, projects go beside one another or no longer do when one is put
        // among them, and what was under the hand may be elsewhere then. So it goes only
        // where it is nearer to the hand: else it would go to and fro.
        let at = self.stack.iter().position(|&s| s == drag.id);
        let (x, y) = at.and_then(|at| self.entry_home(at)).unwrap_or_default();
        if self.rows.columns > 1 && held.distance(Vec2::new(x, y)) >= off - 0.5 {
            self.stack = was;
            self.arrange();
            self.scroll.offset = scrolled;
        }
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

    use crate::workspace::dictating::tests::{Alone, workspace};

    /// A window whose stack has these projects, each with so many sessions, after the one
    /// it begins with, and so full that they go two to a row. Those of `there` are on
    /// another Mac.
    fn stacked(here: &[usize], there: &[usize]) -> Option<Alone> {
        let mut w = workspace()?;
        let mini = Machine {
            name: "mini".to_owned(),
            host: "dev@mini.local".to_owned(),
        };
        w.options.config.machines = vec![mini.clone()];
        let all = here.iter().map(|n| (None, n));
        let all = all.chain(there.iter().map(|n| (Some(&mini), n)));
        let mut order = w.stack.clone();
        for (at, (machine, count)) in all.enumerate() {
            for _ in 0..*count {
                let argv = vec!["/bin/cat".to_owned(), "-".to_owned()];
                let id = w.spawn(Launch::Command { argv, cwd: None }).unwrap();
                order.push(id);
                let dir = format!("~/work/project-{at}");
                let slot = w.slot_mut(id).unwrap();
                slot.project.clone_from(&dir);
                if let Some(machine) = machine {
                    slot.launch = Launch::Remote {
                        machine: machine.clone(),
                        dir,
                        args: Vec::new(),
                        shell: false,
                    };
                }
            }
        }
        w.stack = order;
        w.set_viewport((1700, 900), 1.0, 0.0).unwrap();
        w.arrange();
        assert_eq!(w.rows.columns, 2);
        for heading in &mut w.headings {
            heading.place.snap();
        }
        Some(w)
    }

    #[test]
    fn a_heading_of_half_the_column_keeps_to_it_and_has_its_buttons_when_pointed_at() {
        let Some(mut w) = stacked(&[1, 1, 2, 2, 2, 2, 2], &[1, 1]) else {
            return;
        };
        let halves: Vec<bool> = (0..w.headings.len()).map(|at| w.is_half(at)).collect();
        // (The third of this Mac's has nobody beside it; the ninth is the line of the other.)
        let f = false;
        assert_eq!(halves, [true, true, f, f, f, f, f, f, f, true, true]);
        for at in 0..w.headings.len() {
            if w.headings[at].machine().is_some() {
                continue;
            }
            let (left, width) = w.rows.spans[at];
            w.hover = Hover::None;
            let (cols, whole) = w.heading_room(at);
            let long = w.heading_inset(at) + f32::from(cols) * w.heading_cell();
            assert!(long <= width + 0.01, "{at}: {long} of {width}");
            // At rest the name has all there is of a half, and buttons are not seen.
            assert_eq!(w.shows_heading_buttons(at), !halves[at]);
            assert_eq!(usize::from(cols) == whole, halves[at], "{at}");
            // They are at its end, one beside the other, and where they are is pointed at
            // as them; and the name ends before them.
            let add = w.heading_add_params(at, true).unwrap();
            let star = w.heading_star_params(at, true).unwrap();
            assert!((add.center.x + add.size.x / 2.0 - (left + width)).abs() <= 1.0);
            if !w.in_stack_view(add.center.y) {
                continue;
            }
            assert_eq!(w.hover_at(add.center.truncate()), Hover::HeadingAdd(at));
            assert_eq!(w.hover_at(star.center.truncate()), Hover::HeadingStar(at));
            for hover in [
                Hover::HeadingAdd(at),
                Hover::HeadingStar(at),
                Hover::Heading(at),
            ] {
                w.hover = hover;
                assert!(w.shows_heading_buttons(at));
                let (_, room) = w.heading_room(at);
                if halves[at] {
                    let end = left + w.heading_inset(at) + room as f32 * w.heading_cell();
                    let first = star.center.x.min(add.center.x) - star.size.x / 2.0;
                    assert!(room < whole && end <= first + 1.0, "{at}: {end} {first}");
                }
            }
        }
        // Whoever is beside it is not under the pointer with it. (Drawn, they have names.)
        w.hover = Hover::None;
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), (1700, 900));
        w.render(&to).unwrap();
        // (The last two: the stack is scrolled to the session that is active.)
        let last = w.headings.len() - 1;
        let (left, _) = w.rows.spans[last];
        let y = w.headings[last].place.target().y;
        assert!(halves[last] && w.in_stack_view(y));
        assert_eq!(w.hover_at(Vec2::new(left + 4.0, y)), Hover::Heading(last));
        assert_ne!(w.hover_at(Vec2::new(left - 4.0, y)), Hover::Heading(last));
    }

    /// Behind whichever is active, it has that preview and its label on it, and is over
    /// nothing else: not in one column, nor in two.
    #[test]
    fn the_card_of_the_active_session_is_behind_that_alone() {
        let Some(mut w) = stacked(&[1, 1, 2, 3, 2, 2], &[1, 1]) else {
            return;
        };
        for size in [(1700, 900), (3400, 2400)] {
            w.set_viewport(size, size.0 as f32 / 1700.0, 0.0).unwrap();
            w.arrange();
            let l = w.layout;
            let tile = Vec2::new(l.tile.0, l.tile.1) * w.rows.scale;
            let place = |at: usize| {
                let (x, y) = w.entry_home(at).unwrap();
                let from = Vec2::new(x - tile.x / 2.0 - w.rows.lead, y - tile.y / 2.0);
                let high = tile.y + l.label_gap + l.stack_label_h;
                (from, from + Vec2::new(w.rows.cell_w, high))
            };
            let scrolled = w.scroll.offset;
            for (at, id) in w.stack.iter().enumerate() {
                let (x, y) = w.entry_home(at).unwrap();
                let pose = Pose {
                    x,
                    y,
                    z: 0.0,
                    scale: w.rows.scale,
                    dim: 0.0,
                };
                let card = w.mark_params(w.slot(*id).unwrap(), pose);
                let (from, to) = (
                    card.center.truncate() - card.size / 2.0,
                    card.center.truncate() + card.size / 2.0,
                );
                let over = |a: Vec2, b: Vec2| {
                    from.x < b.x - 1.0 && to.x > a.x + 1.0 && from.y < b.y - 1.0 && to.y > a.y + 1.0
                };
                for other in 0..w.stack.len() {
                    let (a, b) = place(other);
                    if other == at {
                        assert!(from.cmplt(a).all() && to.cmpgt(b).all(), "{size:?} {at}");
                    } else {
                        assert!(!over(a, b), "{size:?}: {at} is over {other}");
                    }
                }
                for (y, (left, width)) in w.rows.headings.iter().zip(&w.rows.spans) {
                    let middle = Vec2::new(left + width / 2.0, y - scrolled);
                    let half = Vec2::new(*width, l.heading_h) / 2.0;
                    assert!(
                        !over(middle - half, middle + half),
                        "{size:?}: {at}, a heading"
                    );
                }
                assert!(from.x >= 0.0 && to.x <= l.stack_w, "{size:?} {at}");
            }
        }
    }

    /// Held still, a preview is put somewhere once: what makes room for it does not have it
    /// go back again. And it is never further from the hand for having been moved.
    #[test]
    fn a_project_that_is_held_somewhere_does_not_go_to_and_fro() {
        for (here, there) in [
            (&[1, 1, 2, 1, 1, 2, 2, 2][..], &[][..]),
            (&[1, 1, 1, 3, 1, 2, 1, 2, 2], &[]),
            (&[2, 2, 2, 1], &[1, 1, 2, 1, 3]),
        ] {
            let Some(mut w) = stacked(here, there) else {
                return;
            };
            let start = w.stack.clone();
            for id in start.clone() {
                for to in 0..start.len() {
                    w.stack.clone_from(&start);
                    w.drag = None;
                    w.arrange();
                    let own = start.iter().position(|of| *of == id).unwrap();
                    if w.placed[own].section != w.placed[to].section {
                        continue;
                    }
                    let (x, y) = w.entry_home(to).unwrap();
                    let drag = StackDrag {
                        id,
                        from: Vec2::ZERO,
                        grab: Vec2::ZERO,
                        moved: true,
                    };
                    w.drag = Some(drag);
                    w.drag_order.clone_from(&start);
                    w.mouse = Vec2::new(x, y);
                    let mut seen = vec![w.stack.clone()];
                    loop {
                        w.place_dragged(drag);
                        if seen.last() == Some(&w.stack) {
                            break;
                        }
                        let before = seen.contains(&w.stack);
                        assert!(!before, "{here:?} {there:?}: {id} at {to}: {seen:?}");
                        seen.push(w.stack.clone());
                    }
                }
            }
        }
    }

    fn at_size(w: &mut Alone, viewport: (u32, u32), scale: f32, font: f32) {
        w.options.config.font_size = Some(font);
        let fonts = w.options.font().load(scale).unwrap();
        w.new_fonts(fonts);
        w.viewport = viewport;
        w.scale = scale;
        w.apply_layout(true);
        w.arrange();
        for heading in &mut w.headings {
            heading.place.snap();
        }
    }

    /// The projects in the order they are in, by the first session each had.
    fn projects(w: &Workspace) -> Vec<ProjectKey> {
        w.headings
            .iter()
            .filter_map(|h| h.project().cloned())
            .collect()
    }

    fn begin(w: &mut Alone, start: &[SessionId], id: SessionId, scrolled: f32) -> StackDrag {
        w.drag = None;
        w.stack = start.to_vec();
        w.scroll.shown = false;
        w.scroll.offset = scrolled;
        w.arrange();
        w.drag_order = start.to_vec();
        let drag = StackDrag {
            id,
            from: Vec2::ZERO,
            grab: Vec2::ZERO,
            moved: true,
        };
        w.drag = Some(drag);
        drag
    }

    /// Wherever the hand is held still, also beyond the ends and beside the column, what
    /// is held settles, and does not go round.
    #[test]
    fn nothing_goes_to_and_fro_wherever_the_hand_is() {
        let mut bad = Vec::new();
        for (here, there) in SHAPES {
            let Some(mut w) = stacked(here, there) else {
                return;
            };
            let start = w.stack.clone();
            let most = w.rows.overflow();
            for scrolled in [0.0, most / 2.0, most] {
                for &id in &start {
                    for x in [40.0, 110.0, 170.0, 260.0] {
                        for step in 0..45 {
                            let y = step as f32 * 20.0;
                            let drag = begin(&mut w, &start, id, scrolled);
                            w.mouse = Vec2::new(x, y);
                            let mut seen = vec![(w.stack.clone(), w.scroll.offset)];
                            for _ in 0..40 {
                                w.place_dragged(drag);
                                let now = (w.stack.clone(), w.scroll.offset);
                                if seen.last() == Some(&now) {
                                    break;
                                }
                                if seen.contains(&now) || seen.len() > 30 {
                                    bad.push(format!("{here:?} {there:?} scrolled {scrolled}: {id} at {x},{y}: {} states", seen.len()));
                                    break;
                                }
                                seen.push(now);
                            }
                        }
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "{} cases, such as {:#?}",
            bad.len(),
            &bad[..bad.len().min(12)]
        );
    }

    const SHAPES: [(&[usize], &[usize]); 9] = [
        (&[1, 1, 2, 1, 1, 2, 2, 2], &[]),
        (&[1, 1, 1, 3, 1, 2, 1, 2, 2], &[]),
        (&[2, 2, 2, 1], &[1, 1, 2, 1, 3]),
        (&[3, 3, 3, 1, 1], &[]),
        (&[2, 2, 2, 2, 1, 1], &[]),
        (&[1, 1, 1, 1, 1, 1, 1, 1, 1], &[]),
        (&[1, 3, 1, 3, 1, 3], &[]),
        (&[1, 1, 1, 1, 1], &[1, 1, 1, 1, 1]),
        (&[1, 1, 2, 3, 1, 1, 2, 1, 1, 3, 1, 1, 1, 2, 1, 1], &[]),
    ];

    /// With the hand going one way, a project goes that way and not back.
    #[test]
    fn a_hand_going_down_takes_a_project_down_only() {
        let mut bad = Vec::new();
        for (here, there) in SHAPES {
            let Some(mut w) = stacked(here, there) else {
                return;
            };
            let start = w.stack.clone();
            for (from, &id) in start.iter().enumerate() {
                let drag = begin(&mut w, &start, id, 0.0);
                let key = w.project_of(w.slot(id).unwrap());
                let (x, y) = w.entry_home(from).unwrap();
                if !w.in_stack_view(y + 60.0) {
                    continue;
                }
                let mut last = projects(&w).iter().position(|k| *k == key).unwrap();
                for step in 0..200 {
                    w.mouse = Vec2::new(x, y + step as f32 * 5.0);
                    if w.mouse.y > 900.0 {
                        break;
                    }
                    w.place_dragged(drag);
                    let now = projects(&w).iter().position(|k| *k == key).unwrap();
                    if now < last {
                        bad.push(format!("{here:?} {there:?}: {id} (place {from}) at +{} from {last} back to {now}", step * 5));
                    }
                    last = now;
                }
            }
            w.drag = None;
        }
        assert!(
            bad.is_empty(),
            "{} cases: {:#?}",
            bad.len(),
            &bad[..bad.len().min(12)]
        );
    }

    /// Nothing of a heading is over another's half, and a click in one half is never the
    /// other's, whatever the size of the letters.
    #[test]
    fn each_half_is_its_own_whatever_the_font() {
        let Some(mut w) = stacked(&[1; 12], &[1, 1, 2]) else {
            return;
        };
        let mut bad = Vec::new();
        for (viewport, scale) in [
            ((1000, 700), 1.0),
            ((1700, 900), 1.0),
            ((2000, 1400), 2.0),
            ((3024, 1890), 2.0),
        ] {
            for font in [9.0, 11.0, 13.0, 15.0, 18.0, 22.0, 26.0, 32.0, 48.0, 72.0] {
                at_size(&mut w, viewport, scale, font);
                if w.rows.columns < 2 {
                    continue;
                }
                let (_target, to) = crate::headless::offscreen_target(w.gpu(), viewport);
                w.hover = Hover::None;
                w.render(&to).unwrap();
                let what = format!("{viewport:?}@{scale} font {font}");
                for at in 0..w.headings.len() {
                    if !w.is_half(at) {
                        continue;
                    }
                    let (left, width) = w.rows.spans[at];
                    let gap = w.layout.pair_gap;
                    let (_, params) = w.heading_params(at, true).unwrap();
                    let right = params.center.x + params.size.x / 2.0;
                    if right > left + width + 1.0 {
                        let into = right - (left + width + gap);
                        bad.push(format!("{what}: heading {at} ends {:.0} past its half ({into:.0} into the next)", right - left - width));
                    }
                    let y = w.headings[at].place.target().y;
                    if !w.in_stack_view(y) {
                        continue;
                    }
                    let mut wrong = 0;
                    for x in 0..=(width as i32) {
                        let hover = w.hover_at(Vec2::new(left + x as f32, y));
                        let its = match hover {
                            Hover::Heading(i) | Hover::HeadingAdd(i) | Hover::HeadingStar(i) => {
                                i == at
                            }
                            _ => true,
                        };
                        wrong += i32::from(!its);
                    }
                    if wrong > 0 {
                        bad.push(format!(
                            "{what}: {wrong} px of {width} of heading {at} are its neighbour's"
                        ));
                    }
                    // Something of the name is left when it is pointed at.
                    w.hover = Hover::Heading(at);
                    let (cols, room) = w.heading_room(at);
                    if room < 2 {
                        bad.push(format!("{what}: pointed at, heading {at} has {room} of {cols} cells for its name"));
                    }
                    w.hover = Hover::None;
                }
            }
        }
        assert!(bad.is_empty(), "{} cases: {bad:#?}", bad.len());
    }

    /// A star clicked twice is as it was: the second click is on the star too.
    #[test]
    fn a_star_is_where_it_was_after_a_click_on_it() {
        let Some(mut w) = stacked(&[1; 12], &[]) else {
            return;
        };
        let mut bad = Vec::new();
        for viewport in [(1300, 900), (1512, 900), (1700, 900), (2000, 1100)] {
            at_size(&mut w, viewport, 1.0, 13.0);
            if w.rows.columns < 2 {
                continue;
            }
            let at = 1;
            w.scroll.offset = 0.0;
            w.scroll.shown = false;
            w.arrange();
            w.options.config.favorites.clear();
            let (_target, to) = crate::headless::offscreen_target(w.gpu(), viewport);
            w.render(&to).unwrap();
            let star = w.heading_star_params(at, true).unwrap().center.truncate();
            assert_eq!(w.hover_at(star), Hover::HeadingStar(at));
            w.toggle_favorite(at);
            let key = w.headings[at].project().cloned().unwrap();
            assert_eq!(w.is_starred(&key), Some(true));
            w.hover = w.hover_at(star);
            w.render(&to).unwrap();
            let hover = w.hover_at(star);
            if hover != Hover::HeadingStar(at) {
                bad.push(format!(
                    "{viewport:?}: where the star was clicked is now {hover:?}"
                ));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// A heading on its way from the right half to a row of its own stays in the column.
    #[test]
    fn a_heading_on_its_way_stays_in_the_column() {
        let Some(mut w) = stacked(&[1, 2, 2, 2, 2, 2, 2], &[]) else {
            return;
        };
        assert!(w.is_half(1));
        let gone = w.stack[0];
        w.stack.retain(|id| *id != gone);
        w.arrange();
        assert_eq!(w.rows.columns, 2);
        assert!(!w.is_half(0));
        let add = w.heading_add_params(0, false).unwrap();
        let end = w.layout.preview_left + w.layout.preview_w;
        let over = add.center.x + add.size.x / 2.0 - end;
        assert!(
            over < 1.0,
            "its button is {over} past the column's end, and the window begins {} past it",
            w.layout.stack_w - end
        );
    }

    /// The heading there is at a point, by its project, and what of it a click is on.
    fn clicked(w: &mut Workspace, at: Vec2, now: Instant) -> Option<(ProjectKey, Hover)> {
        let hover = w.hover_at(at);
        let (Hover::Heading(index) | Hover::HeadingStar(index) | Hover::HeadingAdd(index)) = hover
        else {
            panic!("{hover:?} is no heading");
        };
        let key = w.headings[index].project().cloned().unwrap();
        w.heading_clicked(hover, now).map(|hover| (key, hover))
    }

    /// A button that starts a session is clicked again and again: the project is on a row
    /// of its own after the first time, and its neighbour's button may be there.
    #[test]
    fn a_button_that_is_clicked_again_is_that_project_s_wherever_it_has_gone() {
        for which in [0, 1] {
            let Some((mut w, _target, to)) = drawn(6) else {
                return;
            };
            let add = w.heading_add_params(which, true).unwrap().center.truncate();
            let own = projects(&w)[which].clone();
            w.mouse_move(add.x, add.y);
            // At once it is the name that was clicked: the button was not seen yet.
            let mut now = Instant::now();
            let on = clicked(&mut w, add, now).unwrap().1;
            assert_eq!(on, Hover::Heading(which));
            w.render(&to).unwrap();
            // Then the second of a double click, with a hand that trembles, and slower ones.
            for (off, later) in [(0.0, 300), (0.0, 120), (2.0, 700), (0.0, 1600), (1.0, 2300)] {
                now += Duration::from_millis(later);
                let at = add + Vec2::new(off, off / 2.0);
                w.mouse_move(at.x, at.y);
                let hover = w.hover_at(at);
                let Some(Hover::HeadingAdd(index)) = w.heading_clicked(hover, now) else {
                    panic!("{which}: {hover:?}, {later} ms later");
                };
                assert_eq!(w.headings[index].project(), Some(&own), "{which}, {later}");
                // (What the click does, with a command that is no Claude.)
                let argv = vec!["/bin/cat".to_owned(), "-".to_owned()];
                let id = w.spawn(Launch::Command { argv, cwd: None }).unwrap();
                w.slot_mut(id).unwrap().project.clone_from(&own.dir);
                w.arrange();
                w.render(&to).unwrap();
            }
            // Whoever waits longer than that clicks what is lit there; and whoever brings
            // the pointer to something clicks that at once.
            let late = now + Duration::from_secs(10);
            let hover = w.hover_at(w.mouse);
            assert_eq!(w.heading_clicked(hover, late), Some(hover));
            let last = w.headings.len() - 1;
            if w.in_stack_view(w.headings[last].place.target().y) {
                let there = w.heading_add_params(last, true).unwrap().center;
                w.mouse_move(there.x, there.y);
                w.render(&to).unwrap();
                let now = Instant::now() + Duration::from_millis(300);
                let hover = w.hover_at(there.truncate());
                assert_eq!(w.heading_clicked(hover, now), Some(Hover::HeadingAdd(last)));
            }
        }
    }

    /// Twelve projects of one session each, drawn, scrolled to the top.
    fn drawn(count: usize) -> Option<(Alone, wgpu::Texture, wgpu::TextureView)> {
        let mut w = stacked(&vec![1; count], &[])?;
        at_size(&mut w, (1700, 700), 1.0, 13.0);
        let first = w.stack[0];
        w.activate(first);
        let (target, to) = crate::headless::offscreen_target(w.gpu(), (1700, 700));
        w.render(&to).unwrap();
        w.aim = Default::default();
        Some((w, target, to))
    }

    /// A button that two fingers brought under a resting pointer, and that has been lit
    /// there for two seconds, is that button.
    #[test]
    fn a_button_scrolled_under_the_pointer_and_long_seen_is_the_button() {
        let Some((mut w, _target, to)) = drawn(20) else {
            return;
        };
        let add = w.heading_add_params(1, true).unwrap().center.truncate();
        // (On a preview, and then the next row's heading comes there.)
        let pitch = w.rows.headings[3] - w.rows.headings[1];
        w.mouse_move(add.x, add.y);
        assert_eq!(w.hover, Hover::HeadingAdd(1));
        w.scroll(pitch);
        w.render(&to).unwrap();
        let Hover::HeadingAdd(at) = w.hover else {
            panic!("{:?}", w.hover)
        };
        assert!(w.is_half(at) && w.shows_heading_buttons(at));
        let on = clicked(&mut w, add, Instant::now() + Duration::from_secs(2));
        assert_eq!(on.map(|on| on.1), Some(Hover::HeadingAdd(at)));
    }

    /// The same where the stack was put in order by itself: a session ended elsewhere.
    #[test]
    fn a_button_that_came_there_long_ago_is_the_button() {
        let Some((mut w, _target, to)) = drawn(8) else {
            return;
        };
        let add = w.heading_add_params(1, true).unwrap().center.truncate();
        w.mouse_move(add.x, add.y);
        let gone = w.stack[1];
        w.stack.retain(|id| *id != gone);
        w.arrange();
        w.render(&to).unwrap();
        assert_eq!(w.hover, Hover::HeadingAdd(1));
        let on = clicked(&mut w, add, Instant::now() + Duration::from_secs(5));
        assert_eq!(on.map(|on| on.1), Some(Hover::HeadingAdd(1)));
    }

    /// The wheel is the user's own fingers: what it brought there is clicked.
    #[test]
    fn what_the_wheel_brought_there_is_clicked() {
        let Some((mut w, _target, to)) = drawn(20) else {
            return;
        };
        let (left, _) = w.rows.spans[0];
        let mut none = Vec::new();
        for notches in 1..6 {
            w.scroll.offset = 0.0;
            w.aim = Default::default();
            w.arrange();
            w.render(&to).unwrap();
            // Where a heading will be once it is scrolled so far.
            let y = w.rows.headings[8] - notches as f32 * 56.0;
            w.mouse_move(left + 6.0, y);
            w.wheel(notches as f32);
            w.render(&to).unwrap();
            let hover = w.hover_at(w.mouse);
            if !matches!(hover, Hover::Heading(_)) {
                continue;
            }
            if w.heading_clicked(hover, Instant::now() + Duration::from_millis(600))
                .is_none()
            {
                none.push(format!(
                    "{notches} notches, 600 ms later: {hover:?} is not clicked"
                ));
            }
        }
        assert!(none.is_empty(), "{none:#?}");
    }

    /// Two windows up: the cards of two sessions, one after the other in a full stack, are
    /// not over one another.
    #[test]
    fn two_cards_are_apart() {
        let Some(mut w) = stacked(&[1, 1, 3, 4, 2, 2, 5], &[1, 1]) else {
            return;
        };
        let mut bad = Vec::new();
        for (size, scale) in [
            ((1700, 900), 1.0),
            ((1512, 945), 1.0),
            ((3024, 1890), 2.0),
            ((3400, 2400), 2.0),
        ] {
            w.set_viewport(size, scale, 0.0).unwrap();
            w.arrange();
            let card = |at: usize| {
                let (x, y) = w.entry_home(at).unwrap();
                let pose = Pose {
                    x,
                    y,
                    z: 0.0,
                    scale: w.rows.scale,
                    dim: 0.0,
                };
                let card = w.mark_params(w.slot(w.stack[at]).unwrap(), pose);
                (
                    card.center.truncate() - card.size / 2.0,
                    card.center.truncate() + card.size / 2.0,
                )
            };
            for a in 0..w.stack.len() {
                for b in 0..a {
                    let ((from, to), (f, t)) = (card(a), card(b));
                    let over = (to.min(t) - from.max(f)).min_element();
                    if over > 0.0 {
                        bad.push(format!(
                            "{size:?} columns {}: {b} and {a} by {over}",
                            w.rows.columns
                        ));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "{} {:#?}",
            bad.len(),
            &bad[..bad.len().min(6)]
        );
    }

    /// The pointer leaves the window and comes back to a button at once.
    #[test]
    fn a_button_is_none_at_once_after_the_pointer_was_away() {
        let Some((mut w, _target, to)) = drawn(8) else {
            return;
        };
        let add = w.heading_add_params(0, true).unwrap().center.truncate();
        w.mouse_move(add.x - 50.0, add.y);
        assert_eq!(w.hover, Hover::Heading(0));
        w.mouse_left();
        w.render(&to).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!w.shows_heading_buttons(0));
        w.mouse_move(add.x, add.y);
        let on = clicked(&mut w, add, Instant::now());
        assert_eq!(on.map(|on| on.1), Some(Hover::Heading(0)));
    }

    /// Both of a pair under another Mac's line are shown with that line.
    #[test]
    fn the_right_hand_one_is_shown_with_its_machines_line_too() {
        let there = [1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
        let Some(mut w) = stacked(&[2, 2, 2, 2, 2, 2, 2], &there) else {
            return;
        };
        let first = w.placed.iter().position(|p| p.section == 1).unwrap();
        let home = |w: &Alone, at: usize| w.entry_home(at).unwrap();
        assert!(home(&w, first).1 == home(&w, first + 1).1);
        w.scroll.offset = w.rows.overflow();
        assert_eq!(w.offset_showing(first), w.offset_showing(first + 1));
    }

    // ---- a button clicked again, and what is meant by it ----

    /// Clicks the + of the right-hand one of the first two, and does what it does.
    fn started(w: &mut Alone, to: &wgpu::TextureView) -> (Vec2, ProjectKey, Instant) {
        let add = w.heading_add_params(1, true).unwrap().center.truncate();
        let own = projects(w)[1].clone();
        w.mouse_move(add.x, add.y);
        w.render(to).unwrap();
        let now = Instant::now() + Duration::from_millis(300);
        let hover = w.hover_at(add);
        assert_eq!(w.heading_clicked(hover, now), Some(Hover::HeadingAdd(1)));
        let argv = vec!["/bin/cat".to_owned(), "-".to_owned()];
        let id = w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        w.slot_mut(id).unwrap().project.clone_from(&own.dir);
        w.arrange();
        w.render(to).unwrap();
        (add, own, now)
    }

    fn whose(w: &Alone, hover: Option<Hover>) -> Option<ProjectKey> {
        match hover? {
            Hover::Heading(at) | Hover::HeadingAdd(at) | Hover::HeadingStar(at) => {
                w.headings[at].project().cloned()
            }
            _ => None,
        }
    }

    /// Another project's button, brought under the resting pointer by two fingers or the
    /// wheel after a click on one, is that other project's.
    #[test]
    fn what_fingers_brought_there_after_a_click_is_what_is_clicked() {
        for by_wheel in [false, true] {
            let Some((mut w, _target, to)) = drawn(20) else {
                return;
            };
            let (add, own, now) = started(&mut w, &to);
            w.scroll.offset = 0.0;
            w.retarget(Instant::now());
            // The + of a full or right half further down, brought to the pointer.
            let at = (3..w.headings.len())
                .find(|&at| (w.heading_add_params(at, true).unwrap().center.x - add.x).abs() < 1.0)
                .unwrap();
            let by = w.heading_add_params(at, true).unwrap().center.y - add.y;
            if by_wheel {
                w.wheel(by / 56.0);
            } else {
                w.scroll(by);
            }
            w.render(&to).unwrap();
            assert_eq!(w.hover, Hover::HeadingAdd(at));
            let hover = w.hover;
            let on = w.heading_clicked(hover, now + Duration::from_millis(1500));
            let other = whose(&w, Some(hover));
            assert_ne!(other, Some(own.clone()));
            assert_eq!(
                whose(&w, on),
                other,
                "by wheel: {by_wheel}: {on:?}, lit {hover:?}"
            );
        }
    }

    /// Whoever moves the pointer away and brings it back clicks what is there.
    #[test]
    fn a_pointer_that_went_away_and_came_back_clicks_what_is_lit() {
        let Some((mut w, _target, to)) = drawn(6) else {
            return;
        };
        let (add, _, now) = started(&mut w, &to);
        w.mouse_move(add.x - 60.0, add.y + 90.0);
        w.render(&to).unwrap();
        w.mouse_move(add.x, add.y);
        w.render(&to).unwrap();
        let hover = w.hover;
        let on = w.heading_clicked(hover, now + Duration::from_millis(1800));
        assert_eq!(on, Some(hover), "lit is {hover:?}");
    }

    /// With the clicked project gone, clicks there are not lost for ever.
    #[test]
    fn clicks_are_not_lost_once_the_clicked_project_is_gone() {
        let Some((mut w, _target, to)) = drawn(8) else {
            return;
        };
        let (_, own, now) = started(&mut w, &to);
        let gone: Vec<SessionId> = (w.stack.iter().copied())
            .filter(|id| w.project_of(w.slot(*id).unwrap()) == own)
            .collect();
        w.stack.retain(|id| !gone.contains(id));
        w.arrange();
        w.render(&to).unwrap();
        let hover = w.hover;
        assert!(matches!(hover, Hover::HeadingAdd(_)), "{hover:?}");
        let lost = (1..=6)
            .filter(|n| {
                w.heading_clicked(hover, now + Duration::from_secs(2 * n))
                    .is_none()
            })
            .count();
        assert!(
            lost <= 1,
            "{lost} of 6 clicks, two seconds apart, did nothing"
        );
    }

    /// What is lit under the pointer is what a click is on.
    #[test]
    fn the_button_that_is_lit_is_the_one_that_is_clicked() {
        let Some((mut w, _target, to)) = drawn(6) else {
            return;
        };
        let (_, _, now) = started(&mut w, &to);
        let hover = w.hover;
        let on = w.heading_clicked(hover, now + Duration::from_millis(1500));
        assert_eq!(
            whose(&w, on),
            whose(&w, Some(hover)),
            "lit is {hover:?}, clicked {on:?}"
        );
    }

    /// The wheel turned a moment after the stack went elsewhere by itself.
    #[test]
    fn the_wheel_counts_also_just_after_the_stack_moved_by_itself() {
        let Some((mut w, _target, to)) = drawn(20) else {
            return;
        };
        let (left, _) = w.rows.spans[0];
        let y = w.rows.headings[8] - 56.0;
        w.mouse_move(left + 6.0, y);
        w.aim.moved = Some(Instant::now());
        w.wheel(1.0);
        w.render(&to).unwrap();
        let hover = w.hover;
        assert!(matches!(hover, Hover::Heading(_)), "{hover:?}");
        let on = w.heading_clicked(hover, Instant::now() + Duration::from_millis(700));
        assert_eq!(on, Some(hover));
    }

    /// A finger that slides a hair's breadth on a mouse between two clicks has brought
    /// nothing there: nothing in the stack has moved, or by a pixel.
    #[test]
    fn a_touch_that_scrolls_nothing_does_not_give_the_neighbour_the_click() {
        let mut bad = Vec::new();
        for (count, by) in [(6, 1.0), (6, 6.0), (20, 1.0)] {
            let Some((mut w, _target, to)) = drawn(count) else {
                return;
            };
            let (_, own, now) = started(&mut w, &to);
            let before = w.scroll.offset;
            w.scroll(by);
            w.render(&to).unwrap();
            let moved = w.scroll.offset - before;
            let hover = w.hover;
            let on = w.heading_clicked(hover, now + Duration::from_millis(250));
            if whose(&w, on).is_some_and(|key| key != own) {
                bad.push(format!("{count} projects, a touch of {by}: moved {moved}, and the click is another project's: {on:?}"));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// How many frames a click on a button costs over the next seconds, with nothing else.
    #[test]
    fn a_click_costs_one_frame_later_and_no_more() {
        let Some((mut w, _target, to)) = drawn(6) else {
            return;
        };
        w.options.config.pet = false;
        // (Whatever day it is: a season has frames of its own.)
        w.season.keep(None);
        let count = |w: &mut Alone, ms: u64| {
            let end = Instant::now() + Duration::from_millis(ms);
            let (mut frames, mut due) = (0, Some(Instant::now()));
            while Instant::now() < end {
                let arrived = w.pump();
                let now = Instant::now();
                if arrived || due.is_some_and(|at| at <= now) {
                    let info = w.render(&to).unwrap();
                    frames += 1;
                    due = match info.animating {
                        true => Some(now + Duration::from_millis(16)),
                        false => info.deadline,
                    };
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            frames
        };
        count(&mut w, 1000);
        let before = count(&mut w, 2800);
        let add = w.heading_add_params(1, true).unwrap().center.truncate();
        w.mouse_move(add.x, add.y);
        count(&mut w, 1500);
        let hover = w.hover;
        assert_eq!(
            w.heading_clicked(hover, Instant::now()),
            Some(Hover::HeadingAdd(1))
        );
        let after = count(&mut w, 2800);
        assert!(after <= before + 3, "{before} {after}");
    }

    /// The project goes out of sight as the stack scrolls to its new session by itself, and
    /// a click there is still one on it; nothing else is lit.
    #[test]
    fn a_stack_that_scrolls_by_itself_keeps_the_click() {
        let Some((mut w, _target, to)) = drawn(20) else {
            return;
        };
        let (add, own, now) = started(&mut w, &to);
        for by in [0.0, 60.0, 200.0, 5000.0] {
            let most = w.rows.overflow();
            w.scroll.offset = f32::min(by, most);
            w.aim.moved = Some(Instant::now());
            w.retarget(Instant::now());
            w.render(&to).unwrap();
            let hover = w.hover;
            assert_eq!(whose(&w, Some(hover)), Some(own.clone()), "{by} {hover:?}");
            let there = w.hover_at(add);
            let on = w.heading_clicked(there, now + Duration::from_millis(900));
            assert_eq!(whose(&w, on), Some(own.clone()));
            assert!(w.drag.is_none());
        }
    }

    #[test]
    fn small_slips_of_a_finger_do_not_add_up_over_clicks() {
        let Some((mut w, _target, to)) = drawn(20) else {
            return;
        };
        let (_, own, now) = started(&mut w, &to);
        for n in 1..8 {
            w.scroll(3.0);
            w.render(&to).unwrap();
            let hover = w.hover;
            let on = w.heading_clicked(hover, now + Duration::from_millis(400 * n));
            assert_eq!(whose(&w, on), Some(own.clone()), "{n}");
        }
    }

    /// Away while a panel is open, and back: brought to what is there.
    #[test]
    fn a_trip_through_a_panel_is_a_trip_too() {
        let Some((mut w, _target, to)) = drawn(6) else {
            return;
        };
        let (add, ..) = started(&mut w, &to);
        w.aim.stirred();
        w.open_launcher();
        w.mouse_move(add.x + 200.0, add.y + 90.0);
        w.launcher = None;
        w.mouse_move(add.x, add.y);
        w.render(&to).unwrap();
        let hover = w.hover;
        assert!(matches!(hover, Hover::HeadingAdd(_)), "{hover:?}");
        let on = w.heading_clicked(hover, Instant::now() + Duration::from_millis(400));
        assert_eq!(on, Some(hover));
    }
}
