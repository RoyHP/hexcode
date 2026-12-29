//! The sessions that are up at full size, one or two side by side (a
//! `pane` is such a window, not one of the system's: those are in
//! `popout`): which are up, moving between them, and where each window
//! and each preview is on its way to.
//!
//! The layout of the whole is worked out in `stage`; here is when that is
//! done again, and what grid each terminal then has. A session has one
//! picture, drawn both in its window and in its preview: how that is laid
//! out, with its edge, its glow and the card behind it, is `tile_params`
//! and what is about it.

use super::*;

/// How much more strongly than its glow a tile's edge is tinted.
pub(super) const EDGE_GAIN: f32 = 1.4;

/// A window that is being replaced holds its place, just as it is, until
/// the one replacing it has grown over it. Only a window at least
/// `LEAVING_FROM` of full size does: a smaller one is still on its way out
/// of its preview, and goes back.
const LEAVING_FROM: f32 = 0.9;

/// How round the corners of a session's picture are, in pixels: ten
/// points at full size, less as a preview (`size` is how large it is
/// drawn, 1 being a window at full size).
pub(super) fn pane_radius(scale: f32, size: f32) -> f32 {
    10.0 * scale * (0.45 + 0.55 * size)
}

impl Workspace {
    /// Which full-size column a session occupies, if any.
    pub(super) fn column_of(&self, id: SessionId) -> Option<usize> {
        if self.active == Some(id) {
            Some(usize::from(self.split && self.focus_right))
        } else if self.split && self.second == Some(id) {
            Some(usize::from(!self.focus_right))
        } else {
            None
        }
    }

    pub(super) fn pane_pose(&self, column: usize) -> Pose {
        let (x, y) = self.layout.centers[column.min(1)];
        Pose {
            x,
            y,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        }
    }

    pub(super) fn active_pose(&self) -> Pose {
        self.pane_pose(usize::from(self.split && self.focus_right))
    }

    /// Show a session at full size, in place of the focused window. Its
    /// preview stays where it is in the stack.
    pub fn activate(&mut self, id: SessionId) {
        if self.active == Some(id) || self.slot(id).is_none() {
            return;
        }
        // One in a window of its own is shown there, and nowhere else:
        // that window comes forward.
        if self.pops.has(id) {
            self.pops.raise(crate::popout::Win::Pop(id));
            return;
        }
        self.state_dirty = true;
        self.clicks.cancel();
        let focused = self.window_focused;
        if let Some(old) = self.active_slot_mut() {
            old.session.set_focused(false);
        }
        self.mouse_captured = false;
        self.mouse_held.clear();
        self.selecting = false;
        if self.split && (self.second == Some(id) || self.second.is_none()) && self.active.is_some()
        {
            // Two columns: focus moves across. Either the session is
            // already in the other column, or that column is empty and the
            // session fills it. Nothing leaves the screen.
            self.second = self.active;
            self.focus_right = !self.focus_right;
        }
        // Otherwise it takes the focused window's place.
        self.active = Some(id);
        if let Some(slot) = self.slot_mut(id) {
            slot.session.set_focused(focused);
        }
        self.find_follow();
    }

    /// Switch between one full-size window and two side by side.
    pub fn toggle_split(&mut self) {
        self.state_dirty = true;
        self.split = !self.split;
        if !self.split {
            self.second = None;
            self.focus_right = false;
        }
        self.apply_layout(false);
        // The windows are a new size at once, so they are in their new
        // places at once too, rather than sliding there at the wrong size;
        // and one that is no longer up is gone. A session brought in to
        // fill the second column still grows out of its preview.
        let up = [Some(self.active), self.split.then_some(self.second)];
        for slot in &mut self.slots {
            if up.contains(&Some(Some(slot.session.id))) {
                if let Some(pane) = &mut slot.pane {
                    pane.snap();
                }
            } else {
                slot.pane = None;
            }
        }
        self.fill_second();
    }

    /// In the two-column layout, keep the second column occupied when
    /// there is a session to put in it.
    pub(super) fn fill_second(&mut self) {
        if !self.split || self.second.is_some() {
            return;
        }
        let active = self.active;
        self.second = self
            .stack
            .iter()
            .copied()
            .chain(self.slots.iter().map(|s| s.session.id))
            .find(|id| Some(*id) != active && self.slot(*id).is_some() && !self.pops.has(*id));
    }

    /// Move focus to the other column, and on round whatever sessions
    /// are in windows of their own.
    pub fn focus_other(&mut self) {
        self.focus_around(crate::popout::Win::Main);
    }

    #[allow(dead_code)]
    pub fn activate_first(&mut self) {
        if let Some(id) = self.slots.first().map(|s| s.session.id) {
            self.activate(id);
            let now = Instant::now();
            self.retarget(now);
            for slot in &mut self.slots {
                slot.snap();
            }
        }
    }

    /// Height of one terminal line in physical pixels.
    pub fn line_height(&self) -> f32 {
        self.layout.grid.cell_h as f32
    }

    /// Activate the stack entry at `index` (0 = top).
    pub fn activate_index(&mut self, index: usize) {
        if let Some(&id) = self.stack.get(index) {
            self.activate(id);
        }
    }

    /// Jump to the session that has been waiting for input the longest, one that is unread
    /// before any that is not.
    pub fn activate_next_awaiting(&mut self) {
        if let Some(id) = self.next_to_jump() {
            self.activate(id);
        }
    }

    /// The session that jump goes to, if there is one.
    pub(super) fn next_to_jump(&self) -> Option<SessionId> {
        // Those waiting for the user come before those whose own turn has
        // ended while their subagents work on: these will carry on by
        // themselves, and are only gone to when nothing else waits.
        let now = Instant::now();
        // What has not been opened yet goes before what has: that is marked no
        // more once it has been gone to, so each is come to in turn.
        let unread = self
            .slots
            .iter()
            .filter(|s| !self.in_view(s.session.id) && !s.exited && !s.offline())
            .filter(|s| s.reading.shows())
            .min_by_key(|s| s.tracker.since())
            .map(|s| s.session.id);
        // One not already on screen: those need no finding.
        let fresh = self
            .slots
            .iter()
            .filter(|s| {
                !self.in_view(s.session.id)
                    && !s.exited
                    && s.rank(now) == 0
                    && !s.tracker.waiting_on_agents()
            })
            .min_by_key(|s| s.tracker.since())
            .map(|s| s.session.id);
        // Failing one that is freshly waiting, the next down the stack of
        // those that have waited so long their glow has gone out: taking
        // the longest-waiting each time would go back and forth between
        // two of them. So it would between those waiting on subagents,
        // which are not answered when gone to: they too are taken in turn.
        unread
            .or(fresh)
            .or_else(|| self.next_awaiting(false))
            .or_else(|| self.next_awaiting(true))
    }

    /// The next down the stack, from the active session, of the sessions
    /// waiting for input and not on screen: of those with subagents still
    /// running (`on_agents`), or of the others.
    fn next_awaiting(&self, on_agents: bool) -> Option<SessionId> {
        let from = self
            .active
            .and_then(|active| self.stack.iter().position(|&id| id == active))
            .map_or(0, |at| at + 1);
        let count = self.stack.len();
        (0..count)
            .map(|step| self.stack[(from + step) % count])
            .find(|&id| {
                !self.in_view(id)
                    && self.slot(id).is_some_and(|s| {
                        !s.exited
                            && s.tracker.status() == Status::Awaiting
                            && s.tracker.waiting_on_agents() == on_agents
                    })
            })
    }

    /// The window changed size or moved to a display with another scale.
    pub fn set_viewport(&mut self, viewport: (u32, u32), scale: f32, top_inset: f32) -> Result<()> {
        if viewport == self.viewport && scale == self.scale && top_inset == self.top_inset {
            return Ok(());
        }
        self.top_inset = top_inset;
        // A new scale means a new font size, and with it a new glyph atlas
        // that every existing surface must be rebuilt against.
        let rescaled = scale != self.scale;
        if rescaled {
            let fonts = self.options.font().load(scale)?;
            self.new_fonts(fonts);
        }
        self.viewport = viewport;
        self.scale = scale;
        self.apply_layout(rescaled);
        for slot in &mut self.slots {
            slot.snap();
        }
        Ok(())
    }

    /// Recompute the layout for the current window and column count, and
    /// resize every session to its grid. `rebuild` forces new textures even
    /// if the grid is unchanged (the font changed).
    pub(super) fn apply_layout(&mut self, rebuild: bool) {
        self.layout = Layout::new(
            self.viewport,
            self.scale,
            self.top_inset,
            self.term.cell_metrics(),
            if self.split { 2 } else { 1 },
        );
        // (Each its own: one with something said above its terminal has
        // the rows for that kept clear.)
        let grids: Vec<Grid> = self.slots.iter().map(|slot| self.slot_grid(slot)).collect();
        for (slot, grid) in self.slots.iter_mut().zip(grids) {
            // (One in a window of its own has that window's grid, and
            // its preview here keeps the picture it had.)
            if (rebuild || slot.surface.grid() != grid) && !self.pops.has(slot.session.id) {
                slot.session.resize(grid);
                slot.surface = self.term.create_surface(&self.gpu, grid, false);
                slot.tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
                slot.pane_tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
            }
            slot.session.invalidate();
            slot.last_draw = None;
            slot.label = None;
            slot.pane_label = None;
            slot.agents_mark = None;
        }
        self.launcher_gpu = None;
        self.tags = Default::default();
        self.readout.label = None;
        self.link_note = None;
        if let Some(said) = &mut self.said {
            said.forget_label();
        }
        self.dictation.forget_picture();
        if let Some(find) = &mut self.find {
            find.bar = None;
            find.marks = None;
        }
        for heading in &mut self.headings {
            heading.label = None;
        }
        for mark in &mut self.scroll.marks {
            mark.label = None;
        }
        self.arrange();
        // A new size is not something to slide into.
        for heading in &mut self.headings {
            heading.place.snap();
        }
        self.retarget(Instant::now());
    }

    /// Set where every preview and every window is heading.
    pub(super) fn retarget(&mut self, now: Instant) {
        // The stack follows the active session: whenever another becomes
        // active, by whatever means, it scrolls to show that one.
        if self.scroll.followed != self.active {
            self.scroll.followed = self.active;
            if let Some(id) = self.active {
                self.reveal(id);
            }
        }
        self.scroll.shown = self.active_shown();
        let layout = self.layout;
        let panes = [self.pane_pose(0), self.pane_pose(1)];
        let (active, split) = (self.active, self.split);
        let scrolled = self.scroll.offset;
        let places = self.rows.headings.iter().zip(&self.rows.spans);
        for (heading, (&y, &(x, _))) in self.headings.iter_mut().zip(places) {
            let mut rest = heading.place.target();
            (rest.x, rest.y) = (x, y - scrolled);
            heading.place.set_target(rest);
        }
        // The entry being dragged is wherever it is held, within the stack.
        let held = self
            .drag
            .filter(|d| d.moved)
            .map(|d| (d.id, self.held_at(d)));
        let places: Vec<((f32, f32), Option<usize>)> = self
            .slots
            .iter()
            .map(|s| {
                let id = s.session.id;
                let index = self.stack.iter().position(|&e| e == id).unwrap_or(0);
                let at = self.entry_home(index).unwrap_or((layout.stack_x, 0.0));
                (at, self.column_of(id))
            })
            .collect();
        for (slot, (at, column)) in self.slots.iter_mut().zip(places) {
            let id = slot.session.id;
            // Sessions on screen and sessions with something to say are at
            // full strength; the rest are set back.
            let lit = column.is_some() || slot.tracker.rank(now) < 2;
            let home = stack_home(&layout, at, if lit { 0.0 } else { 0.22 });
            match held {
                Some((dragged, at)) if dragged == id => {
                    slot.motion = Motion::at(Pose {
                        x: at.x,
                        y: at.y,
                        dim: 0.0,
                        ..home
                    });
                }
                _ => slot.motion.set_target(home),
            }
            match column {
                Some(c) => {
                    // A window grows out of its preview. With two up, the
                    // one without focus is set back a touch so it is clear
                    // where typing goes.
                    let from = slot.motion.pose();
                    let pose = Pose {
                        dim: if split && Some(id) != active {
                            0.16
                        } else {
                            0.0
                        },
                        ..panes[c]
                    };
                    slot.pane
                        .get_or_insert_with(|| Motion::at(from))
                        .set_target(pose);
                }
                None => {
                    if let Some(pane) = &mut slot.pane {
                        // A window that was up stays exactly as it is
                        // while the one taking its place grows over it:
                        // one thing moves, and nothing behind it does.
                        // One that had not got far out of its preview
                        // goes back into it.
                        let at = pane.target();
                        let up = pane.pose().scale >= LEAVING_FROM;
                        pane.set_target(if up {
                            Pose {
                                dim: at.dim,
                                ..panes[usize::from(at.x > panes[0].x + 1.0)]
                            }
                        } else {
                            home
                        });
                    }
                }
            }
        }
    }

    /// Where a session's full-size window is, once it has come to rest
    /// there.
    pub(super) fn shown_pose(&self, slot: &Slot) -> Option<Pose> {
        self.column_of(slot.session.id)?;
        slot.pane
            .as_ref()
            .filter(|pane| pane.placed())
            .map(Motion::target)
    }

    /// The mark of a session shown at full size: a blue card behind its preview and
    /// its label, plainest for the window with focus. It has the whole of the place
    /// that the two have, and a little round that, but reaches neither what is under it
    /// nor what is beside it, nor the heading over it.
    pub(super) fn mark_params(&self, slot: &Slot, pose: Pose) -> TileParams {
        let (s, l) = (self.scale, &self.layout);
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let (round, foot) = self.mark_reach();
        let left = pose.x - tile.x / 2.0 - self.rows.lead - round;
        let right = left + self.rows.cell_w.max(tile.x) + 2.0 * round;
        let top = pose.y - tile.y / 2.0 - (l.label_gap - 1.5 * s).max(1.0);
        let bottom = pose.y + tile.y / 2.0 + l.label_gap + l.stack_label_h + foot;
        let (from, to) = (
            Vec2::new(left, top).round(),
            Vec2::new(right, bottom).round(),
        );
        let [r, g, b] = sections::color(false).map(|c| f32::from(c) / 255.0);
        TileParams {
            radius: 8.0 * s,
            border_color: [r, g, b, slot.mark_level],
            border_width: (2.0 * s).round().max(1.0),
            icon: Icon::Blank,
            fill: [r * 0.55, g * 0.55, b * 0.62, 0.55 * slot.mark_level],
            ..TileParams::plain(((from + to) / 2.0).extend(pose.z), to - from)
        }
    }

    /// How far that card goes beyond what it is behind, at the sides and at the foot. (In
    /// a full stack two may come one under the other.)
    pub(super) fn mark_reach(&self) -> (f32, f32) {
        let sides = (6.0 * self.scale).min(self.layout.pair_gap / 2.0 - 1.0);
        (sides.round(), (4.5 * self.scale).round())
    }

    /// How to draw a session's picture: as its full-size window (`pane`) or
    /// as its preview in the stack.
    pub(super) fn tile_params(&self, slot: &Slot, pose: Pose, pane: bool) -> TileParams {
        let s = self.scale;
        let is_active = pane;
        let focused = self.split && Some(slot.session.id) == self.active;
        // With two windows up, the one taking keystrokes has the brighter
        // edge; in the stack, the previews of the sessions on screen do.
        let edge = if !pane {
            0.13 + 0.80 * slot.mark_level
        } else if focused {
            0.42
        } else {
            0.13
        };
        let glow = [slot.glow_color[0], slot.glow_color[1], slot.glow_color[2]];
        TileParams {
            center: Vec3::new(pose.x, pose.y, pose.z),
            size: Vec2::new(self.layout.tile.0, self.layout.tile.1) * pose.scale,
            radius: pane_radius(s, pose.scale),
            border_color: [1.0, 1.0, 1.0, edge],
            border_width: (s * if is_active { 1.0 } else { 1.5 }).max(1.0),
            // A full-size window shows its status as a border tint only;
            // the aura is for finding sessions in the stack.
            glow_color: [
                glow[0],
                glow[1],
                glow[2],
                if is_active { 0.0 } else { slot.glow_level },
            ],
            glow_radius: if pane {
                30.0 * s
            } else {
                // (On its card a preview glows as far as the card goes: the blue of
                // that is not to be green or orange.)
                let near = 7.0 * s;
                self.stack_glow() + (near - self.stack_glow()) * slot.mark_level.min(1.0)
            },
            opacity: 1.0,
            // A remote session whose connection is down shows its last
            // screen, visibly set back.
            // So does the window of one that typing is held back from.
            // And the preview of one that is in a window of its own.
            dim: self.popped_dim(
                slot,
                if slot.offline() {
                    pose.dim.max(0.45)
                } else if pane && slot.guarded(self.options.config.billing_guard) {
                    pose.dim.max(0.3)
                } else {
                    pose.dim
                },
            ),
            shadow: 1.0,
            progress: slot.glow_progress,
            // A preview's edge can say something its glow does not (that
            // subagents are still at work); a window's is the glow's.
            accent: if pane {
                (slot.glow_level * EDGE_GAIN).min(0.9)
            } else {
                (slot.glow_level * slot.edge_gain).min(0.9)
            },
            accent_color: if pane { glow } else { slot.edge_color },
            icon: Icon::None,
            fill: [0.0; 4],
            clip: None,
            crop: self.popped_crop(slot),
            cuts: 0,
        }
    }

    /// The grid a session's terminal has: the window's, less a row at the
    /// top for each line said above it. Those rows are the line's own, so
    /// that it lies over nothing the program draws.
    pub(super) fn slot_grid(&self, slot: &Slot) -> Grid {
        let lines = self
            .billing_words(slot)
            .map_or(0, |words| words.lines().count());
        self.layout.grid.with_clear_rows(lines as u16)
    }

    /// Give each session the grid it is to have now, where that is not
    /// the one it has: something came to be said above its terminal, or no
    /// longer is, and the terminal is shorter or longer by those rows.
    /// Returns whether any was changed.
    pub(super) fn refit(&mut self) -> bool {
        let grids: Vec<Grid> = self.slots.iter().map(|slot| self.slot_grid(slot)).collect();
        let mut changed = false;
        for (slot, grid) in self.slots.iter_mut().zip(grids) {
            // (One in a window of its own is fitted to that window.)
            if slot.surface.grid() == grid || self.pops.has(slot.session.id) {
                continue;
            }
            slot.session.resize(grid);
            slot.surface = self.term.create_surface(&self.gpu, grid, false);
            slot.tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
            slot.pane_tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
            slot.session.invalidate();
            slot.last_draw = None;
            changed = true;
        }
        changed
    }

    pub(super) fn badge_radius(&self) -> f32 {
        (11.0 * self.scale).round()
    }

    /// The middle of the place kept clear at a full-size window's
    /// top-right corner: the corner itself, pulled in where that would
    /// leave the app's window. (Where its close button was: see
    /// `WindowUp`. A preview's buttons are in `popout::buttons`.)
    pub(super) fn corner_kept(&self, slot: &Slot, pose: Pose) -> Vec2 {
        let corner = Scene::corners(self.viewport, &self.tile_params(slot, pose, true))[1];
        let r = self.badge_radius() + 2.0;
        Vec2::new(
            corner.x.min(self.viewport.0 as f32 - r),
            corner.y.max(r + self.top_inset),
        )
    }
}
