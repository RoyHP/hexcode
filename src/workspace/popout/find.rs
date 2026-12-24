//! Find, in a session's own window.
//!
//! The bar is the main window's bar, and works as it does there: Cmd+F
//! opens it, what is typed is looked for in what the session has printed,
//! Cmd+G and Shift+Cmd+G go from match to match, Cmd+E looks for what is
//! selected, Escape closes it. What differs is whose it is. The main
//! window has one bar, for the session in its focused window; a session's
//! own window has one of its own, drawn in that window's picture with
//! that window's fonts, and neither knows of the other: both can be open
//! at once, each over its own session, and what is typed in one window is
//! looked for in that one alone. What was last looked for is remembered
//! for the app, and is what a bar opened anywhere starts with.
//!
//! A search goes with the window it was begun in. When its session moves
//! to another (out of the main window, or back into it) the search is
//! over, as it is when another session takes the focused window's place.
//!
//! What the keys do is said in `popout::find_key`; where the bar goes, in
//! `popout::find_corner`.

use super::*;
use crate::popout::FindKey;

/// The find bar of a session's own window, while it is open.
pub(super) struct PopFind {
    input: search::Input,
    /// The bar as it was last drawn, and the picture of it.
    bar: Option<(search::Bar, TermSurface, TileGpu)>,
    /// The highlights: a picture of their own, the size of the terminal's
    /// and see-through but for them, and whether there are any in it.
    marks: Option<(TermSurface, TileGpu)>,
    marked: bool,
}

impl PopFind {
    /// The pictures are to be drawn again: the glyphs they were drawn
    /// from have moved, or are another size.
    pub(super) fn forget(&mut self) {
        self.bar = None;
        self.marks = None;
    }
}

impl PopOut {
    /// What the find bar says beside what is looked for.
    fn find_status(&self, slot: &Slot) -> search::Status {
        let found = slot.session.search_found();
        search::Status {
            total: found.map(|found| (found.total, found.more)),
            current: found.and_then(|found| found.current),
            screen_only: slot.session.full_screen(),
            claude: slot.is_claude(),
        }
    }

    /// The find bar's grid: as many cells across as there is room for in
    /// the window, up to what it needs. None in no room at all.
    fn find_grid(&self, status: &search::Status, rows: u16) -> Option<Grid> {
        let cell = self.term.cell_metrics();
        let pad = (FIND_PAD * self.scale).round();
        let room = popout::find_room(self.tile_size().x, cell.width, FIND_INSET * self.scale, pad);
        Some(Grid {
            cols: search::bar_cols(room, status)?,
            rows,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: pad as u32,
            top: 0,
        })
    }

    /// Whether the window is wide enough for a find bar.
    fn find_room(&self) -> bool {
        self.find_grid(&search::Status::default(), 1).is_some()
    }

    /// The top-left corner of a find bar of the given size.
    fn find_corner(&self, size: Vec2) -> Vec2 {
        let at = popout::find_corner(
            self.place.origin(),
            self.tile_size().into(),
            size.into(),
            self.surface.grid().top as f32,
            FIND_INSET * self.scale,
        );
        Vec2::from(at)
    }

    /// The part of the terminal that the find bar lies over (see
    /// `popout::find_covers`).
    fn find_covers(&self, slot: &Slot) -> Option<(u16, u16)> {
        let status = self.find_status(slot);
        let grid = self.find_grid(&status, 1)?;
        let bar = search::bar(&self.find.as_ref()?.input, &status, grid.cols, None);
        let size = Vec2::new(
            f32::from(grid.cols) * grid.cell_w as f32,
            bar.rows.len() as f32 * grid.cell_h as f32,
        ) + 2.0 * grid.pad as f32;
        let cells = self.surface.grid();
        let (left, top) = self.place.origin();
        let first = (
            left + cells.pad as f32,
            top + (cells.pad + cells.top) as f32,
        );
        Some(popout::find_covers(
            self.find_corner(size).into(),
            size.into(),
            first,
            (cells.cell_w, cells.cell_h),
        ))
    }

    /// Where the find bar is drawn.
    pub(super) fn find_params(&self) -> Option<(&TileGpu, TileParams)> {
        let (_, surface, tile) = self.find.as_ref()?.bar.as_ref()?;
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

    /// What was found, lit over the terminal: where the terminal is, and
    /// set back as far as it is.
    pub(super) fn find_marks(&self, window: &TileParams) -> Option<(&TileGpu, TileParams)> {
        let find = self.find.as_ref().filter(|find| find.marked)?;
        let (_, tile) = find
            .marks
            .as_ref()
            .filter(|(marks, _)| marks.has_content())?;
        Some((
            tile,
            TileParams {
                radius: window.radius,
                dim: window.dim,
                ..TileParams::plain(window.center, window.size)
            },
        ))
    }

    /// Which part of the find bar a point is on.
    pub(super) fn find_at(&self, point: Vec2) -> Option<search::Part> {
        let (bar, surface, _) = self.find.as_ref()?.bar.as_ref()?;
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
    /// if they have. In a window with no room for a bar the search is
    /// over: one that cannot be seen must not go on taking what is typed.
    pub(super) fn draw_find(
        &mut self,
        slot: &mut Slot,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        if self.find.is_none() {
            return;
        }
        let status = self.find_status(slot);
        let pointed = match self.hover {
            PopHover::Find(part) => Some(part),
            _ => None,
        };
        let Some(grid) = self.find_grid(&status, 1) else {
            self.find = None;
            self.find_held.clear();
            slot.session.search_set(None);
            return;
        };
        let Some(find) = &mut self.find else { return };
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
                    let surface = self.term.create_surface(gpu, grid, false);
                    let tile = scene.create_tile(gpu, &surface.view);
                    (surface, tile)
                }
            };
            self.term.draw(gpu, encoder, &mut surface, frame);
            find.bar = Some((bar, surface, tile));
        }
        let grid = self.surface.grid();
        if !find
            .marks
            .as_ref()
            .is_some_and(|(marks, _)| marks.grid() == grid)
        {
            let marks = self.term.create_surface(gpu, grid, true);
            let tile = scene.create_tile(gpu, &marks.view);
            find.marks = Some((marks, tile));
            slot.session.invalidate_marks();
        }
        match (slot.session.take_marks(), &mut find.marks) {
            (Some(frame), Some((marks, _))) => {
                find.marked = !frame.changed.is_empty();
                self.term.draw(gpu, encoder, marks, frame);
            }
            // Nothing is being looked for: there is nothing to light.
            (None, _) if slot.session.search_found().is_none() => find.marked = false,
            _ => {}
        }
    }

    /// The find bar, for diagnostics, as the main window's is described:
    /// the search itself, then what the bar says, where it is in this
    /// window and where its buttons are, in points.
    pub(super) fn describe_find(&self, slot: &Slot) -> Vec<String> {
        let Some(find) = &self.find else {
            return Vec::new();
        };
        let id = self.session;
        let search = slot.session.search_describe().unwrap_or_else(|| {
            let scope = if slot.session.full_screen() {
                "screen"
            } else {
                "scrollback"
            };
            format!("query=\"\" scope={scope} matches=none")
        });
        let mut lines = vec![format!("search: session {id} {search}")];
        let status = self.find_status(slot);
        let Some(grid) = self.find_grid(&status, 1) else {
            lines.push(format!(
                "search bar (session {id}'s own window): no room for it"
            ));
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
            "search bar (session {id}'s own window): {} at={:.0},{:.0} size={:.0}x{:.0}",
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
        if let Some((covered, from)) = self.find_covers(slot) {
            line.push_str(&format!(" covers={covered} rows from column {from}"));
        }
        lines.push(line);
        lines
    }
}

impl Workspace {
    /// A session is leaving its own window: the search begun there is
    /// over. What was looked for is what a bar offers the next time.
    pub(super) fn pop_find_left(&mut self, pop: &PopOut) {
        let Some(find) = &pop.find else {
            return;
        };
        let text = find.input.text().to_owned();
        self.find_remember(&text);
        if let Some(slot) = self.slot_mut(pop.session) {
            slot.session.search_set(None);
        }
    }

    pub(super) fn pop_find_close(&mut self, id: SessionId) {
        let Some((pop, slot)) = self.pop_parts(id) else {
            return;
        };
        let Some(find) = pop.find.take() else {
            return;
        };
        slot.session.search_set(None);
        if matches!(pop.hover, PopHover::Find(_)) {
            pop.hover = PopHover::None;
        }
        pop.redraw = true;
        let text = find.input.text().to_owned();
        self.find_remember(&text);
    }

    /// The bar of a session's own window, opened if it is not open: with
    /// what was last looked for in it, to begin with. Returns false in a
    /// window with no room for one.
    fn pop_find_bar(&mut self, id: SessionId) -> bool {
        let last = self.find_last.clone();
        let Some(pop) = self.pops.get_mut(id) else {
            return false;
        };
        if pop.find.is_none() {
            if !pop.find_room() {
                return false;
            }
            let mut input = search::Input::default();
            input.set(&last);
            pop.find = Some(PopFind {
                input,
                bar: None,
                marks: None,
                marked: false,
            });
        }
        pop.redraw = true;
        true
    }

    /// Have the session look for what its window's bar now says.
    fn pop_find_apply(&mut self, id: SessionId) {
        let Some((pop, slot)) = self.pop_parts(id) else {
            return;
        };
        let Some(find) = &pop.find else { return };
        slot.session.search_set(Needle::new(find.input.text()));
        pop.redraw = true;
    }

    /// Open the find bar in a session's own window, or if it is open,
    /// select what is in it: either way, what is typed next is what is
    /// looked for.
    pub(super) fn pop_find_open(&mut self, id: SessionId) {
        if self.pop_find_bar(id)
            && let Some(find) = self.pops.get_mut(id).and_then(|pop| pop.find.as_mut())
        {
            find.input.select_all();
        }
        self.pop_find_apply(id);
    }

    /// Look for `text` in a session's own window, as if it had been typed
    /// into the bar there; for nothing at all, close the bar.
    fn pop_find(&mut self, id: SessionId, text: &str) {
        if text.is_empty() {
            self.pop_find_close(id);
            return;
        }
        if self.pop_find_bar(id)
            && let Some(find) = self.pops.get_mut(id).and_then(|pop| pop.find.as_mut())
        {
            find.input.set(text);
        }
        self.pop_find_apply(id);
    }

    /// Go to the next older match, or the next newer one.
    pub(super) fn pop_find_step(&mut self, id: SessionId, older: bool) {
        let Some((pop, slot)) = self.pop_parts(id) else {
            return;
        };
        let Some(find) = &pop.find else { return };
        let text = find.input.text().to_owned();
        let covered = pop.find_covers(slot);
        slot.session.search_step(older, covered);
        pop.redraw = true;
        self.find_remember(&text);
    }

    /// With the bar closed, look for what was last looked for and go to
    /// the nearest match.
    pub(super) fn pop_find_again(&mut self, id: SessionId, older: bool) {
        self.pop_find_open(id);
        self.pop_find_step(id, older);
    }

    /// Look for the text that is selected in the window's session: one
    /// line of it.
    pub(super) fn pop_find_selection(&mut self, id: SessionId) {
        let text = self.slot(id).and_then(|slot| slot.session.selection_text());
        let Some(line) = text.as_deref().and_then(|text| text.lines().next()) else {
            return;
        };
        let line = line.trim().to_owned();
        if line.is_empty() {
            return;
        }
        if self.pop_find_bar(id)
            && let Some(find) = self.pops.get_mut(id).and_then(|pop| pop.find.as_mut())
        {
            find.input.set(&line);
            find.input.select_all();
        }
        self.pop_find_apply(id);
    }

    /// Text for the find bar of a session's own window, if it is open:
    /// typed, pasted or composed. Returns whether the bar took it.
    pub(super) fn pop_find_typed(&mut self, id: SessionId, text: &str) -> bool {
        let Some(find) = self.pops.get_mut(id).and_then(|pop| pop.find.as_mut()) else {
            return false;
        };
        if find.input.insert(text) {
            self.pop_find_apply(id);
        }
        if let Some(pop) = self.pops.get_mut(id) {
            pop.redraw = true;
        }
        true
    }

    /// A key while the find bar is open in a session's own window.
    /// Returns None for a key that is not the bar's, and when no bar is
    /// open there.
    pub(super) fn pop_find_key(&mut self, id: SessionId, input: &KeyInput) -> Option<KeyOutcome> {
        let pop = self.pops.get(id)?;
        pop.find.as_ref()?;
        let here = pop.find_held.contains(&input.key);
        let what = popout::find_key(input, here, self.options.option_as_alt);
        match what {
            FindKey::Pass => return None,
            FindKey::Nothing => return Some(KeyOutcome::Handled),
            FindKey::Paste => return Some(KeyOutcome::Paste),
            FindKey::Step { older } => self.pop_find_step(id, older),
            FindKey::Select => self.pop_find_open(id),
            FindKey::Selection => self.pop_find_selection(id),
            FindKey::Close => self.pop_find_close(id),
            FindKey::Backspace | FindKey::Clear => {
                let changed = self
                    .pops
                    .get_mut(id)
                    .and_then(|pop| pop.find.as_mut())
                    .is_some_and(|find| match what {
                        FindKey::Backspace => find.input.backspace(),
                        _ => find.input.clear(),
                    });
                if changed {
                    self.pop_find_apply(id);
                }
            }
            FindKey::Type => {
                if let Some(text) = &input.text {
                    self.pop_find_typed(id, text);
                }
            }
        }
        self.last_key = Some(Instant::now());
        Some(KeyOutcome::Handled)
    }

    /// Look for `text` in a window, as if it had been typed into the bar
    /// there; for nothing at all, close the bar.
    pub fn find_in(&mut self, win: Win, text: &str) {
        match win {
            Win::Main => self.find(text),
            Win::Pop(id) => self.pop_find(id, text),
            Win::Adjutant => {}
        }
    }
}
