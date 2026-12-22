//! The find bar in the main window: opening it, what is typed in it,
//! going from match to match, and drawing it with what was found lit up
//! over the terminal. The looking itself is the session's (see `search`,
//! which also lays out the bar), and the bar in a session's own window is
//! in `popout::find`.

use super::*;

/// The find bar keeps this far, in points, from the top and the sides of
/// the window it is in; and there is this much around its words.
pub(super) const FIND_INSET: f32 = 6.0;
pub(super) const FIND_PAD: f32 = 5.0;

/// The find bar, while it is open. It belongs to the session in the
/// focused window and has the keyboard; when another session takes that
/// window's place, or focus goes to the other window, the search is over.
pub(super) struct Find {
    pub(super) session: SessionId,
    input: search::Input,
    /// The bar as it was last drawn, and the picture of it.
    pub(super) bar: Option<(search::Bar, TermSurface, TileGpu)>,
    /// The highlights: a picture of their own, the size of the terminal's
    /// and see-through but for them, drawn over the window alone. (The
    /// preview in the stack is the terminal's picture, and stays as the
    /// program drew it.) And whether there are any in it.
    pub(super) marks: Option<(TermSurface, TileGpu)>,
    pub(super) marked: bool,
}

impl Workspace {
    // ---- find ------------------------------------------------------------

    /// The bar goes with its session: once that is no longer the one in
    /// the focused window, or is gone, the search is over. So it is when
    /// the window has no room for a bar at all: one that cannot be seen
    /// must not go on taking what is typed.
    pub(super) fn find_follow(&mut self) {
        if self
            .find
            .as_ref()
            .is_some_and(|find| Some(find.session) != self.active || !self.find_room())
        {
            self.find_close();
        }
    }

    /// Whether the focused window is wide enough for a find bar.
    fn find_room(&self) -> bool {
        self.find_grid(&search::Status::default(), 1).is_some()
    }

    pub(super) fn find_close(&mut self) {
        let Some(find) = self.find.take() else {
            return;
        };
        self.find_remember(find.input.text());
        if let Some(slot) = self.slot_mut(find.session) {
            slot.session.search_set(None);
        }
        if matches!(self.hover, Hover::Find(_)) {
            self.hover = Hover::None;
        }
    }

    /// What was looked for is what the bar offers the next time it is
    /// opened: what it said when it was closed or a match was gone to,
    /// not every letter on the way there.
    pub(super) fn find_remember(&mut self, text: &str) {
        if !text.is_empty() {
            self.find_last = text.to_owned();
        }
    }

    /// The bar for the session in the focused window, opened if it is not
    /// open: with what was last looked for in it, to begin with.
    fn find_bar(&mut self) -> Option<&mut Find> {
        self.find_follow();
        let session = self.active?;
        if self.find.is_none() {
            if !self.find_room() {
                return None;
            }
            let mut input = search::Input::default();
            input.set(&self.find_last);
            self.find = Some(Find {
                session,
                input,
                bar: None,
                marks: None,
                marked: false,
            });
        }
        self.find.as_mut()
    }

    /// Have the session look for what the bar now says.
    fn find_apply(&mut self) {
        let Some(find) = &self.find else { return };
        let (session, needle) = (find.session, Needle::new(find.input.text()));
        if let Some(slot) = self.slot_mut(session) {
            slot.session.search_set(needle);
        }
    }

    /// Open the find bar, or if it is open, select what is in it: either
    /// way, what is typed next is what is looked for.
    pub fn find_open(&mut self) {
        if let Some(find) = self.find_bar() {
            find.input.select_all();
        }
        self.find_apply();
    }

    /// Look for `text` in the focused window, as if it had been typed
    /// into the bar; for nothing at all, close the bar.
    pub fn find(&mut self, text: &str) {
        if text.is_empty() {
            self.find_close();
            return;
        }
        if let Some(find) = self.find_bar() {
            find.input.set(text);
        }
        self.find_apply();
    }

    /// Go to the next older match, or the next newer one.
    pub(super) fn find_step(&mut self, older: bool) {
        let Some(find) = &self.find else { return };
        let (session, text) = (find.session, find.input.text().to_owned());
        self.find_remember(&text);
        let covered = self.find_covers();
        if let Some(slot) = self.slot_mut(session) {
            slot.session.search_step(older, covered);
        }
    }

    /// The part of the focused window's terminal that the find bar lies
    /// over: so many rows at the top, from such a column on. A match gone
    /// to is brought out from under it.
    fn find_covers(&self) -> Option<(u16, u16)> {
        let status = self.find_status()?;
        let grid = self.find_grid(&status, 1)?;
        let bar = search::bar(&self.find.as_ref()?.input, &status, grid.cols, None);
        let size = Vec2::new(
            f32::from(grid.cols) * grid.cell_w as f32,
            bar.rows.len() as f32 * grid.cell_h as f32,
        ) + 2.0 * grid.pad as f32;
        let corner = self.find_corner(size);
        // Where the terminal's first cell is.
        let pose = self.active_pose();
        let cells = self
            .active
            .and_then(|id| self.slot(id))
            .map_or(self.layout.grid, |slot| slot.surface.grid());
        let origin = Vec2::new(
            pose.x - self.layout.tile.0 / 2.0,
            pose.y - self.layout.tile.1 / 2.0,
        ) + Vec2::new(cells.pad as f32, (cells.pad + cells.top) as f32);
        let rows = ((corner.y + size.y - origin.y) / cells.cell_h.max(1) as f32).ceil();
        let from = ((corner.x - origin.x) / cells.cell_w.max(1) as f32).floor();
        Some((rows.max(0.0) as u16, from.max(0.0) as u16))
    }

    /// With the bar closed, look for what was last looked for and go to
    /// the nearest match.
    pub(super) fn find_again(&mut self, older: bool) {
        self.find_open();
        self.find_step(older);
    }

    /// Look for the text that is selected in the focused window: one line
    /// of it.
    pub(super) fn find_selection(&mut self) {
        let text = self
            .active_slot_mut()
            .and_then(|slot| slot.session.selection_text());
        let Some(line) = text.as_deref().and_then(|text| text.lines().next()) else {
            return;
        };
        let line = line.trim().to_owned();
        if line.is_empty() {
            return;
        }
        if let Some(find) = self.find_bar() {
            find.input.set(&line);
            find.input.select_all();
        }
        self.find_apply();
    }

    /// Text for the find bar, if it is open: typed, pasted or composed.
    /// Returns whether the bar took it.
    pub(super) fn find_typed(&mut self, text: &str) -> bool {
        self.find_follow();
        let Some(find) = &mut self.find else {
            return false;
        };
        if find.input.insert(text) {
            self.find_apply();
        }
        true
    }

    /// A key while the find bar is open. The bar has the keyboard: what
    /// is typed is looked for, and nothing typed reaches the session.
    /// Returns None for a shortcut that is not the bar's own, which does
    /// what it always does.
    pub(super) fn find_key(&mut self, input: &KeyInput) -> Option<KeyOutcome> {
        self.find_follow();
        self.find.as_ref()?;
        let pressed = input.action == KeyAction::Press;
        // A key let go here went down before the bar was open (one that
        // went down in the bar never gets this far): whoever heard it go
        // down hears it come up.
        if input.action == KeyAction::Release {
            return None;
        }
        let shift = input.mods.contains(Mods::SHIFT);
        if input.mods.contains(Mods::SUPER) {
            match input.key {
                Key::G => self.find_step(!shift),
                Key::F | Key::A if pressed => self.find_open(),
                Key::E if pressed => self.find_selection(),
                // The bar is what is closed, not the session under it.
                Key::W if pressed => self.find_close(),
                Key::Backspace => {
                    if self.find.as_mut().is_some_and(|find| find.input.clear()) {
                        self.find_apply();
                    }
                }
                Key::V if pressed => return Some(KeyOutcome::Paste),
                Key::F | Key::A | Key::E | Key::W | Key::V => {}
                _ => return None,
            }
            if is_typing(input) {
                self.last_key = Some(Instant::now());
            }
            return Some(KeyOutcome::Handled);
        }
        // A key held since before the bar was open is not typing in it.
        if is_modifier(input.key) || !(pressed || self.find_held.contains(&input.key)) {
            return Some(KeyOutcome::Handled);
        }
        self.last_key = Some(Instant::now());
        let ctrl = input.mods.contains(Mods::CTRL);
        // Where Option is Alt, a key pressed with it is a command for the
        // program and not something to look for.
        let alt = input.mods.contains(Mods::ALT) && self.options.option_as_alt;
        match input.key {
            // (The rest of this press of Escape, its repeats and its
            // release, is nobody's: see `key`.)
            Key::Escape if pressed => self.find_close(),
            Key::Escape => {}
            Key::Enter | Key::NumpadEnter => self.find_step(!shift),
            Key::ArrowUp => self.find_step(true),
            Key::ArrowDown => self.find_step(false),
            Key::Backspace => {
                if self
                    .find
                    .as_mut()
                    .is_some_and(|find| find.input.backspace())
                {
                    self.find_apply();
                }
            }
            Key::U if ctrl => {
                if self.find.as_mut().is_some_and(|find| find.input.clear()) {
                    self.find_apply();
                }
            }
            _ => {
                if !ctrl
                    && !alt
                    && let Some(text) = &input.text
                {
                    self.find_typed(text);
                }
            }
        }
        Some(KeyOutcome::Handled)
    }

    /// What the find bar says beside what is looked for.
    fn find_status(&self) -> Option<search::Status> {
        let slot = self.slot(self.find.as_ref()?.session)?;
        let found = slot.session.search_found();
        Some(search::Status {
            total: found.map(|found| (found.total, found.more)),
            current: found.and_then(|found| found.current),
            screen_only: slot.session.full_screen(),
            claude: slot.is_claude(),
        })
    }

    /// The find bar's grid: as many cells across as there is room for in
    /// the window, up to what it needs. None in no room at all.
    fn find_grid(&self, status: &search::Status, rows: u16) -> Option<Grid> {
        let cell = self.term.cell_metrics();
        let pad = (FIND_PAD * self.scale).round();
        let taken = self.badge_radius() + 2.0 * FIND_INSET * self.scale + 2.0 * pad;
        let room = (self.layout.tile.0 - taken) / cell.width.max(1) as f32;
        Some(Grid {
            cols: search::bar_cols(room.max(0.0) as usize, status)?,
            rows,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: pad as u32,
            top: 0,
        })
    }

    /// The top-left corner of a find bar of the given size: in the top
    /// right of the focused window, as far in from its corner as it was
    /// when a close button was there (the room is kept: see `WindowUp`).
    fn find_corner(&self, size: Vec2) -> Vec2 {
        let pose = self.active_pose();
        let tile = Vec2::new(self.layout.tile.0, self.layout.tile.1);
        let inset = FIND_INSET * self.scale;
        Vec2::new(
            pose.x + tile.x / 2.0 - self.badge_radius() - inset - size.x,
            pose.y - tile.y / 2.0 + inset,
        )
        .round()
    }

    /// Where the find bar is drawn.
    pub(super) fn find_params(&self) -> Option<(&TileGpu, TileParams)> {
        let find = self.find.as_ref()?;
        let (_, surface, tile) = find.bar.as_ref()?;
        if Some(find.session) != self.active {
            return None;
        }
        let size = Vec2::new(surface.width() as f32, surface.height() as f32);
        let center = self.find_corner(size) + size / 2.0;
        Some((
            tile,
            TileParams {
                radius: BUBBLE_RADIUS * self.scale,
                border_color: [1.0, 1.0, 1.0, BUBBLE_EDGE],
                border_width: self.scale.max(1.0),
                glow_radius: 10.0 * self.scale,
                shadow: 0.9,
                ..TileParams::plain(center.extend(0.0), size)
            },
        ))
    }

    /// Which part of the find bar a point is on.
    pub(super) fn find_at(&self, point: Vec2) -> Option<search::Part> {
        let find = self.find.as_ref()?;
        let (bar, surface, _) = find.bar.as_ref()?;
        if Some(find.session) != self.active {
            return None;
        }
        let size = Vec2::new(surface.width() as f32, surface.height() as f32);
        let local = point - self.find_corner(size);
        if !(local.cmpge(Vec2::ZERO).all() && local.cmplt(size).all()) {
            return None;
        }
        let grid = surface.grid();
        let cell = (local - Vec2::splat(grid.pad as f32))
            / Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
        let col = cell.x.floor().clamp(0.0, f32::from(grid.cols - 1)) as u16;
        let row = cell.y.floor().clamp(0.0, f32::from(grid.rows - 1)) as u16;
        Some(bar.part_at(col, row))
    }

    /// Draw the find bar, if what it says has changed, and the highlights,
    /// if they have.
    pub(super) fn draw_find(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(status) = self.find_status() else {
            return;
        };
        let pointed = match self.hover {
            Hover::Find(part) => Some(part),
            _ => None,
        };
        let wide = self.find_grid(&status, 1);
        let Some(find) = &mut self.find else { return };
        match wide {
            None => find.bar = None,
            Some(grid) => {
                let bar = search::bar(&find.input, &status, grid.cols, pointed);
                let grid = Grid {
                    rows: bar.rows.len() as u16,
                    ..grid
                };
                let same = |(drawn, surface, _): &(search::Bar, TermSurface, TileGpu)| {
                    *drawn == bar && surface.grid() == grid
                };
                if !find.bar.as_ref().is_some_and(same) {
                    let frame = Frame {
                        rows: grid.rows,
                        full: true,
                        changed: (0..).zip(bar.rows.iter().cloned()).collect(),
                        bg: search::BAR_FILL,
                        cursor: Some(Cursor {
                            x: bar.cursor,
                            y: 0,
                            shape: CursorShape::Bar,
                            color: LABEL_COLOR,
                            text: None,
                        }),
                        composing: None,
                    };
                    // The picture is kept while it is the right size.
                    let (mut surface, tile) = match find.bar.take() {
                        Some((_, surface, tile)) if surface.grid() == grid => (surface, tile),
                        _ => {
                            let surface = self.term.create_surface(&self.gpu, grid, false);
                            let tile = self.scene.create_tile(&self.gpu, &surface.view);
                            (surface, tile)
                        }
                    };
                    self.term.draw(&self.gpu, encoder, &mut surface, frame);
                    find.bar = Some((bar, surface, tile));
                }
            }
        }
        let Some(slot) = self
            .slots
            .iter_mut()
            .find(|slot| slot.session.id == find.session)
        else {
            return;
        };
        let grid = slot.surface.grid();
        if !find
            .marks
            .as_ref()
            .is_some_and(|(marks, _)| marks.grid() == grid)
        {
            let marks = self.term.create_surface(&self.gpu, grid, true);
            let tile = self.scene.create_tile(&self.gpu, &marks.view);
            find.marks = Some((marks, tile));
            slot.session.invalidate_marks();
        }
        match (slot.session.take_marks(), &mut find.marks) {
            (Some(frame), Some((marks, _))) => {
                find.marked = !frame.changed.is_empty();
                self.term.draw(&self.gpu, encoder, marks, frame);
            }
            // Nothing is being looked for: there is nothing to light.
            (None, _) if slot.session.search_found().is_none() => find.marked = false,
            _ => {}
        }
    }

    /// The find bar, for diagnostics: the search itself, then what the
    /// bar says, where it is and where its buttons are, in points.
    pub(super) fn describe_find(&self) -> Vec<String> {
        let Some(find) = &self.find else {
            return Vec::new();
        };
        let Some(slot) = self.slot(find.session) else {
            return Vec::new();
        };
        let search = slot.session.search_describe().unwrap_or_else(|| {
            let scope = if slot.session.full_screen() {
                "screen"
            } else {
                "scrollback"
            };
            format!("query=\"\" scope={scope} matches=none")
        });
        let mut lines = vec![format!("search: session {} {search}", find.session)];
        let status = self.find_status().unwrap_or_default();
        let Some(grid) = self.find_grid(&status, 1) else {
            lines.push("search bar: no room for it".to_owned());
            return lines;
        };
        let bar = search::bar(&find.input, &status, grid.cols, None);
        let pad = grid.pad as f32;
        let size = Vec2::new(
            f32::from(grid.cols) * grid.cell_w as f32,
            bar.rows.len() as f32 * grid.cell_h as f32,
        ) + 2.0 * pad;
        let corner = self.find_corner(size);
        let s = self.scale;
        let said: Vec<String> = (0..bar.rows.len())
            .map(|row| format!("{:?}", bar.text(row)))
            .collect();
        let mut line = format!(
            "search bar: {} at={:.0},{:.0} size={:.0}x{:.0}",
            said.join(" / "),
            corner.x / s,
            corner.y / s,
            size.x / s,
            size.y / s,
        );
        let middle = corner.y + pad + grid.cell_h as f32 / 2.0;
        for (name, part) in [
            ("older", search::Part::Older),
            ("newer", search::Part::Newer),
            ("close", search::Part::Close),
        ] {
            if let Some(cells) = bar.middle_of(part) {
                let x = corner.x + pad + cells * grid.cell_w as f32;
                line.push_str(&format!(" {name}={:.0},{:.0}", x / s, middle / s));
            }
        }
        if find.input.selected() {
            line.push_str(" (all selected)");
        }
        lines.push(line);
        lines
    }
}
