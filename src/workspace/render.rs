//! A frame of the main window, from the beginning to the end (`render`).
//!
//! First everything that goes by time is seen to: what slides, glows and
//! fades is moved on, and whoever has something due does it. Then the
//! pictures that have changed are drawn again, the terminals' and the
//! labels'. Then the tiles are put in order from the back to the front,
//! each where the module it belongs to says it goes, and drawn. Last, the
//! caller is told when to come again: at once while something moves, by a
//! time while something is due, and otherwise not at all.
//!
//! With it is what the frame alone goes by: how often it draws what, the
//! order of its layers, and when it is drawn though nothing about it has
//! changed. (A session's own window has a frame of its own: see
//! `popout`.)

use super::*;

/// Previews in the stack are brought up to date together, this often at the
/// most; the active terminal is at once. (Each by itself, as many frames a
/// second would be drawn as all of them print at different moments: the whole
/// window for a spinner a few pixels high.)
pub(super) const PREVIEW_INTERVAL: Duration = Duration::from_millis(250);
/// A frame that is drawn for something else takes them along if they are due
/// so soon: the snow's, say, or the pulse's.
const PREVIEW_EARLY: Duration = Duration::from_millis(50);
/// Frame interval while only the awaiting pulse is animating: as the snow's, so
/// that the two share their frames. The glow can last an hour, and drawing
/// thirty frames a second for a slow pulse is a waste of battery.
const PULSE_INTERVAL: Duration = Duration::from_millis(100);
/// When the previews in the stack are brought up to date: all that have
/// something new in one frame.
#[derive(Debug, Default)]
pub(super) struct Previews {
    /// When they last were.
    drawn: Option<Instant>,
    /// Some has printed since, and waits for the next time, which is then.
    due: Option<Instant>,
}

impl Previews {
    /// Whether it is time, or will be so soon.
    fn are_due(&self, now: Instant, soon: Duration) -> bool {
        self.next(now) <= now + soon
    }

    /// When it is next time: now, if they have not been for long enough.
    fn next(&self, now: Instant) -> Instant {
        let next = self.drawn.map_or(now, |drawn| drawn + PREVIEW_INTERVAL);
        next.max(now)
    }

    pub(super) fn take_due(&mut self) -> Option<Instant> {
        self.due.take()
    }

    /// One has printed something. Whether that is to be drawn now: if not, it is
    /// when it is time.
    pub(super) fn printed(&mut self, now: Instant) -> bool {
        let next = self.next(now);
        self.due = (next > now).then_some(next);
        self.due.is_none()
    }
}

/// How often the countdown on the active window's border is refreshed.
pub(super) const COUNTDOWN_INTERVAL: Duration = Duration::from_secs(1);
pub(super) const BACKGROUND: [u8; 3] = [11, 12, 15];
/// How strongly a session glows while its connection is down. It is as it
/// was when last heard from, and nothing can be done about it from here:
/// its glow says so without calling for anyone.
const OFFLINE_GLOW: f32 = 0.3;
/// How often the time to a reset is brought up to date while it is shown.
const USAGE_INTERVAL: Duration = Duration::from_secs(60);

/// Scheduling hints returned from [`Workspace::render`].
#[derive(Clone, Copy, Debug)]
pub struct FrameInfo {
    /// Something is in motion; render again on the next display refresh.
    pub animating: bool,
    /// Otherwise render again no later than this.
    pub deadline: Option<Instant>,
    /// Something was drawn. Not when the frame would have been exactly
    /// the one the window shows already: then there is nothing to show.
    pub drawn: bool,
}

/// How long the main window may go on showing what it was last drawn
/// with while frames come that are not drawn, as the same as it (see
/// `Scene::draw`). Should one of them have been another after all, the
/// window would show what it no longer should, for as long as nothing
/// else drew it: it is drawn whatever it shows once it has shown the
/// same this long.
const SHOWN_AT_MOST: Duration = Duration::from_secs(1);

/// Whether the main window's frame `now` is drawn whatever it shows: it
/// was last drawn at `drawn`, long enough ago. (While something moves
/// every frame is drawn anyway.)
fn draw_anyway(now: Instant, drawn: Option<Instant>, animating: bool) -> bool {
    !animating && drawn.is_some_and(|at| now >= at + SHOWN_AT_MOST)
}

/// When the main window is to be drawn whatever it shows, the window
/// having last been drawn at `drawn`, after a frame that was not drawn
/// (`skipped`: it was the same as the one shown). Only after such a
/// frame: one that was drawn asks for nothing, so that after the window
/// is drawn this once nothing at all comes of this until another frame
/// is not drawn.
fn drawn_anyway_at(drawn: Option<Instant>, skipped: bool, animating: bool) -> Option<Instant> {
    drawn
        .filter(|_| skipped && !animating)
        .map(|at| at + SHOWN_AT_MOST)
}

/// What a frame draws, from the back to the front: the falling snow
/// behind everything, then all there is in the window, then the snow that
/// has settled about it (which no window's shadow falls on, and which is
/// no part of the window for anything that goes through its tiles), a
/// present at rest in front of that, then a panel that is open over it,
/// and over everything the sleigh, the last thing drawn.
fn frame_layers<T>(
    snow: Vec<T>,
    window: Vec<T>,
    settled: Vec<T>,
    present: Option<T>,
    panel: impl IntoIterator<Item = T>,
    sleigh: Option<T>,
) -> Vec<T> {
    let mut layers = snow;
    layers.extend(window);
    layers.extend(settled);
    layers.extend(present);
    layers.extend(panel);
    layers.extend(sleigh);
    layers
}

/// Where a present is drawn among a frame's layers: one at rest, or one that
/// floats, in front
/// of all there is in the window and under a panel open over it (the
/// first of these), and one that falls to an edge over the panel too,
/// just under the sleigh (the second). It is never among the window's
/// own tiles: nothing that keeps clear of those keeps clear of it.
pub(super) fn present_layers<T>(present: Option<(T, bool)>) -> (Option<T>, Option<T>) {
    match present {
        Some((tile, false)) => (Some(tile), None),
        Some((tile, true)) => (None, Some(tile)),
        None => (None, None),
    }
}

impl Workspace {
    /// Draw everything into `target`.
    pub fn render(&mut self, target: &wgpu::TextureView) -> Result<FrameInfo> {
        // (Whatever had this window drawn may be for a session's own to
        // show as well.)
        self.pops.news();
        self.tend_theme();
        self.tend_colour_panel();
        self.tend_composing();
        let now = Instant::now();
        let dt = self
            .last_frame
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        self.last_frame = Some(now);
        let clock = now.duration_since(self.epoch).as_secs_f32();
        self.find_follow();
        // A session with something newly said above its terminal, or no
        // longer, has its terminal made shorter or longer by those rows.
        let refitted = self.refit();

        // A session that turned out to belong to another project moves
        // under that project's heading.
        // And when the list of machines changes, their sections are in
        // its new order.
        let relisted = self.listed != self.options.config.machines;
        if relisted || self.slots.iter().any(|slot| slot.regroup) {
            for slot in &mut self.slots {
                slot.regroup = false;
            }
            self.arrange();
        }
        // A preview dragged to the top or bottom of a scrolled stack takes
        // the stack with it, slowly, so that it can be dropped anywhere it
        // can go: as far as the first and the last place of its own
        // section, and no further, or it would be taken out of sight of
        // every place there is for it.
        let mut drag_scrolls = false;
        if let Some(drag) = self.drag.filter(|d| d.moved)
            && let Some((top, bottom)) = self.stack_clip()
            && let Some((first, last)) = self.drag_scroll_bounds(drag.id)
        {
            let zone = DRAG_SCROLL_ZONE * self.scale;
            let y = self.mouse.y;
            let push = ((y - (bottom - zone)) / zone).clamp(0.0, 1.0)
                - ((top + zone - y) / zone).clamp(0.0, 1.0);
            let by = push * DRAG_SCROLL_SPEED * self.scale * dt.min(0.05);
            let to = sections::drag_scrolled(self.scroll.offset, by, first, last);
            if push != 0.0 && self.scroll_stack_to(to, true) {
                self.place_dragged(drag);
            }
            // It goes on for as long as there is further to go that way.
            let most = self.rows.overflow();
            let further = if push > 0.0 {
                last.min(most) - self.scroll.offset
            } else {
                self.scroll.offset - first.max(0.0)
            };
            drag_scrolls = push != 0.0 && further > 0.5;
        }
        self.retarget(now);
        // The usage readout says as much as there is room for.
        let today = SystemTime::now();
        self.usage.tidy(today);
        let readings = self.usage.readings(today);
        let room = self.usage_room().map_or(0, |(_, cols)| cols);
        self.readout.plain = usage::line(&readings, room);
        // Tiles move under a still pointer when the stack rearranges.
        let dragging = self.drag.is_some_and(|d| d.moved);
        let (hover, hover_until) = match self.mouse_inside && !self.panel_open() && !dragging {
            true => self.under_the_pointer(now),
            false => (Hover::None, None),
        };
        self.hover = hover;
        self.heading_shown(now);
        self.readout.shown = self.usage_shown(&readings, room);
        let counting = self.readout.shown != self.readout.plain;
        // So does text: another link, or none, may be under it now.
        self.point_links(self.hover, false);
        let mut animating = drag_scrolls || refitted;
        // What holds typing back stands out for a moment after something
        // was held back, and settles.
        animating |= self.slots.iter().any(|slot| slot.guard.stress(now) > 0.0);
        let mut pulsing = false;
        let mut deadline: Option<Instant> = None;
        let mut sooner = |t: Instant| deadline = Some(deadline.map_or(t, |d: Instant| d.min(t)));
        if let Some(at) = hover_until {
            sooner(at);
        }
        // A dictation that is on is seen to: whether its session still
        // has the keyboard, and what only time brings about.
        if let Some(at) = self.tend_dictating(now) {
            sooner(at);
        }
        // What a right click copied is said for a moment.
        match self.said.as_ref().map(|said| said.until(self.active, now)) {
            Some(Some(until)) => sooner(until),
            _ => self.said = None,
        }
        // The line that shows how far a stack is scrolled stays a moment
        // after it last moved, then fades.
        let bar = match self
            .scroll
            .moved
            .map(|at| now.saturating_duration_since(at))
        {
            Some(age) if age < BAR_STAYS => {
                sooner(now + (BAR_STAYS - age));
                Some(1.0)
            }
            Some(age) if age < BAR_STAYS + BAR_FADES => {
                animating = true;
                Some(1.0 - (age - BAR_STAYS).as_secs_f32() / BAR_FADES.as_secs_f32())
            }
            _ => {
                self.scroll.moved = None;
                None
            }
        };
        // Sessions scrolled out of the stack are not drawn, and nothing
        // is done to keep them fit to be: their pulse, their picture.
        // (Who is looked at may have changed with a window, and what a session does with
        // time alone.)
        self.tend_unread();
        let hidden: Vec<bool> = self
            .slots
            .iter()
            .map(|slot| self.out_of_sight(slot))
            .collect();

        // The readout changes by itself when a window resets or a machine
        // has been quiet too long, and the time to a reset moves on while
        // it is shown: a frame then, and none in between.
        if let Some(at) = self.usage.next_change(today) {
            sooner(now + at.duration_since(today).unwrap_or_default());
        }
        // A file whose path was clicked is opened once it is plain that
        // the click was not the first of two.
        match self.file_pending.take() {
            Some((file, due)) if now >= due => self.files_out.push(file),
            Some((file, due)) => {
                sooner(due);
                self.file_pending = Some((file, due));
            }
            None => {}
        }
        // So is a picture whose path was clicked, in the viewer; and the
        // preview of one comes once the pointer has rested on its path.
        if let Some(at) = self.viewer_tend(now) {
            sooner(at);
        }
        if counting {
            sooner(now + USAGE_INTERVAL);
        }

        // (The season before all that goes by it.)
        if let Some(at) = self.tend_season(now) {
            sooner(at);
        }
        let fallen = self.snow.clock().fallen();
        let flakes = self.let_it_snow(now);
        self.gift.flakes = flakes.map(|_| self.snow.clock().fallen() != fallen);
        if let Some(at) = flakes {
            sooner(at);
        }
        if let Some(at) = self.tend_pet(now) {
            sooner(at);
        }
        // (The day first: it tells the sleigh how often it comes.)
        if let Some(at) = self.tend_eve(now) {
            sooner(at);
        }
        // (The queue before those who take turns, and again after: what
        // it lets go sets out in this frame, and what has just ended is
        // seen to have.)
        self.tend_turns(now);
        heed_sleigh(self.tend_santa(now), &mut animating, &mut sooner);
        heed_sleigh(self.tend_present(now), &mut animating, &mut sooner);
        heed_sleigh(self.tend_unwrapping(now), &mut animating, &mut sooner);
        if let Some(at) = self.tend_drift(now) {
            sooner(at);
        }
        self.tend_snowman();
        self.tend_lights();
        if let Some(at) = self.tend_valentine(now) {
            sooner(at);
        }
        heed_sleigh(self.tend_callers(now), &mut animating, &mut sooner);
        heed_sleigh(self.tend_perch(now), &mut animating, &mut sooner);
        heed_sleigh(self.tend_runners(now), &mut animating, &mut sooner);
        heed_sleigh(self.settle_turns(now), &mut animating, &mut sooner);
        if let Some(at) = self.tend_launcher(now) {
            sooner(at);
        }
        if let Some(at) = self.tend_changes(now) {
            sooner(at);
        }
        // In the settings the pet's looks are shown moving: a frame when
        // what they show changes, and none in between, nor any while the
        // window cannot be seen.
        if self.settings.is_some() && self.window_visible {
            // (The looks wear the hat as the pet does: in the cold
            // months, with the winter theme on.)
            let hat = self.pet_calendar().winter() && self.options.config.snow;
            let costume = self.pet_costume();
            let come = self.season.has_come();
            if let Some(panel) = &mut self.settings {
                let (changed, next) = panel.tick(now, hat);
                let season = self.season.today().map(|today| today.season);
                self.launcher_dirty |=
                    changed | panel.costume(costume) | panel.season(season) | panel.reveal(come);
                // (Not while the page of themes covers them: nothing
                // there moves.)
                if !panel.choosing_theme() {
                    sooner(next);
                }
            }
        }
        let ease = 1.0 - (-dt * 9.0).exp();
        let panes = [self.active, if self.split { self.second } else { None }];
        for heading in &mut self.headings {
            animating |= heading.place.step(dt);
        }
        for slot in &mut self.slots {
            if let Some(pane) = &mut slot.pane {
                animating |= pane.step(dt);
            }
        }
        // The windows that are up have all arrived: whatever they replaced
        // is covered, and can go.
        let arrived = self
            .slots
            .iter()
            .filter(|slot| panes.contains(&Some(slot.session.id)))
            .all(|slot| slot.pane.as_ref().is_none_or(Motion::settled));
        for (slot, &hidden) in self.slots.iter_mut().zip(&hidden) {
            animating |= slot.motion.step(dt);
            let shown = panes.contains(&Some(slot.session.id));
            if !shown && arrived && slot.pane.as_ref().is_some_and(Motion::settled) {
                slot.pane = None;
            }
            let mark = if panes[0] == Some(slot.session.id) {
                1.0
            } else if shown {
                0.45
            } else {
                0.0
            };
            let diff = mark - slot.mark_level;
            if diff.abs() < 0.01 {
                slot.mark_level = mark;
            } else {
                slot.mark_level += diff * ease.max(0.05);
                animating = true;
            }
            // A subagent not heard of for a long time is forgotten: the
            // labels and the marker follow from the count, below.
            // (One more frame then: what is lit goes by it too.)
            animating |= slot.tracker.expire_agents(now);
            // A note that has been up long enough goes.
            match slot.note.as_ref().and_then(|note| note.until) {
                Some(until) if now >= until => {
                    slot.note = slot.coming.note();
                    animating = true;
                }
                Some(until) => sooner(until),
                None => {}
            }
            if let Some(expiry) = slot.tracker.agents_expiry() {
                sooner(expiry);
            }
            let Glow {
                color,
                edge,
                mut intensity,
                progress,
                mut animated,
            } = slot.tracker.glow(now, clock);
            if intensity > 0.0 && slot.offline() {
                // What it was doing when its connection went, nobody can
                // do anything about until it is back: no pulse calls for
                // attention, and the glow is faint and steady. Only the
                // countdown still moves, as on a window, where it can be
                // seen.
                if (animated || progress < 1.0) && !hidden {
                    sooner(now + COUNTDOWN_INTERVAL);
                }
                intensity = intensity.min(OFFLINE_GLOW);
                animated = false;
            } else if animated
                && crate::popout::glow_steady(
                    panes.contains(&Some(slot.session.id)),
                    self.pops.visible(slot.session.id),
                )
            {
                // (So does one in a window of its own that can be seen,
                // where the bar says the same: see `glow_steady`.)
                // The active window shows only a border tint, where the
                // pulse cannot be seen: hold it steady and just refresh the
                // countdown now and then instead of redrawing every frame.
                intensity = 0.8;
                animated = false;
                sooner(now + COUNTDOWN_INTERVAL);
            } else if intensity > 0.0 && slot.tracker.waiting_on_agents() && !hidden {
                // Steady too, around a session whose subagents work on.
                sooner(now + COUNTDOWN_INTERVAL);
            }
            // A pulse nobody can see is not worth a frame.
            animated &= !hidden;
            pulsing |= animated;
            slot.glow_progress = progress;
            if intensity > 0.0 {
                // An edge in a colour of its own is drawn at full strength,
                // however faint the glow around it.
                let gain = if edge == color { EDGE_GAIN } else { 3.0 };
                // Take the colour at once when lighting up from dark, so a
                // new glow never fades in through the previous colour.
                if slot.glow_level < 0.02 {
                    slot.glow_color = color;
                    slot.edge_color = edge;
                    slot.edge_gain = gain;
                }
                for (current, target) in slot.glow_color.iter_mut().zip(color) {
                    *current += (target - *current) * ease;
                }
                for (current, target) in slot.edge_color.iter_mut().zip(edge) {
                    *current += (target - *current) * ease;
                }
                let diff = gain - slot.edge_gain;
                if diff.abs() < 0.01 {
                    slot.edge_gain = gain;
                } else {
                    slot.edge_gain += diff * ease.max(0.05);
                    animating = true;
                }
            }
            let diff = intensity - slot.glow_level;
            if animated || hidden || diff.abs() < 0.01 {
                slot.glow_level = intensity;
            } else {
                slot.glow_level += diff * ease.max(0.05);
                animating = true;
            }
            if let Some(expiry) = slot.tracker.glow_expiry()
                && expiry > now
            {
                sooner(expiry);
            }
        }

        // What is being looked for is looked for again in what has been
        // printed since, now or in a moment.
        if let Some(find) = &self.find
            && let Some(slot) = self.slots.iter_mut().find(|s| s.session.id == find.session)
            && let Some(at) = slot.session.search_tick(now)
        {
            sooner(at);
        }

        // Redraw terminal textures whose content changed.
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let atlas_before = self.term.atlas_generation();
        // (Looked at again: what has just come into sight is drawn now.)
        let hidden: Vec<bool> = self
            .slots
            .iter()
            .map(|slot| self.out_of_sight(slot))
            .collect();
        self.previews.due = None;
        let together = self.previews.are_due(now, PREVIEW_EARLY);
        for (slot, hidden) in self.slots.iter_mut().zip(&hidden) {
            // (One that has just come into sight, or has no picture yet, is not
            // kept waiting.)
            let new = !std::mem::replace(&mut slot.in_sight, !hidden);
            let new = new || !slot.surface.has_content() || slot.last_draw.is_none();
            if *hidden {
                continue;
            }
            // The picture of one in a window of its own is drawn there:
            // its preview here keeps the one it had.
            if !slot.session.needs_frame() || self.pops.has(slot.session.id) {
                continue;
            }
            let is_active = panes.contains(&Some(slot.session.id));
            let is_preview = crate::popout::pace(is_active, false) == crate::popout::Pace::Preview;
            if is_preview && !new && !together && !slot.owed {
                sooner(self.previews.next(now));
                continue;
            }
            if is_preview && together {
                self.previews.drawn = Some(now);
            }
            let taken = slot.session.take_frame()?;
            slot.owed = is_preview && taken.is_none();
            let Some(mut frame) = taken else {
                // Held by synchronized output: more output will wake us,
                // and the timeout guards against a stuck application.
                sooner(match is_preview {
                    true => now + PREVIEW_INTERVAL,
                    false => now + Duration::from_millis(50),
                });
                continue;
            };
            if !self.term.accepts(&slot.surface, &frame) {
                slot.session.invalidate();
                match slot.session.take_frame()? {
                    Some(full) => frame = full,
                    None => continue,
                }
            }
            if self.term.is_noop(&slot.surface, &frame) {
                continue;
            }
            self.term
                .draw(&self.gpu, &mut encoder, &mut slot.surface, frame);
            slot.last_draw = Some(now);
        }
        self.count_edge_marks(now);
        self.draw_labels(&mut encoder);
        self.tend_plates();
        self.draw_find(&mut encoder);
        self.draw_dictation(&mut encoder);
        self.draw_pet(&mut encoder);
        self.draw_cards(&mut encoder);
        self.draw_launcher(&mut encoder);
        self.draw_shelf();
        self.draw_away(&mut encoder);
        let canvas = self.main_canvas();
        self.viewer
            .draw(canvas, &mut self.term, &self.gpu, &self.scene, &mut encoder);
        // A close button pressed once waits for its second press only
        // while it is the one in this picture, where it was; and the
        // picture is drawn again when it has waited long enough.
        if let Some(until) = self.armed_tend(now) {
            sooner(until);
        }
        self.draw_armed(&mut encoder);
        if self.term.atlas_generation() != atlas_before {
            self.launcher_dirty = true;
            // Glyph positions moved: every terminal and label must rebuild.
            self.tags = Default::default();
            self.readout.label = None;
            for heading in &mut self.headings {
                heading.label = None;
            }
            if let Some(view) = &mut self.pet {
                view.words = None;
            }
            for mark in &mut self.scroll.marks {
                mark.label = None;
            }
            self.link_note = None;
            if let Some(said) = &mut self.said {
                said.forget_label();
            }
            self.viewer.forget_labels();
            self.redraw_cards();
            self.dictation.forget_picture();
            if let Some(find) = &mut self.find {
                find.bar = None;
                find.marks = None;
            }
            for slot in &mut self.slots {
                slot.session.invalidate();
                slot.label = None;
                slot.pane_label = None;
                slot.agents_mark = None;
                slot.badge.redraw();
                slot.unlinked_note = None;
                slot.billing_mark = None;
                slot.billing_note = None;
                slot.guard_note = None;
            }
            animating = true;
        }

        // The stack first: the cards behind the entries on screen, then the
        // entries, lower ones beneath higher ones, and the headings: all of
        // it kept to what can be seen of a stack that scrolls, and nothing
        // drawn that is out of sight. Over that, what a scrolled stack shows at its edges,
        // and the entry being dragged above them all; then the full-size
        // windows, those still on their way beneath those in place.
        let held = self.drag.filter(|d| d.moved).map(|d| d.id);
        let clip = self.stack_clip();
        let clipped = |params: TileParams| TileParams { clip, ..params };
        let mut tiles: Vec<(&TileGpu, TileParams)> = Vec::new();
        // The pet is behind everything but the snow: whatever passes over
        // it goes in front.
        self.add_pet(&mut tiles);
        let resting: Vec<(&Slot, Pose)> = (self.stack.iter().rev())
            .filter(|&&id| Some(id) != held)
            .filter_map(|&id| self.slot(id))
            .map(|slot| (slot, slot.motion.pose()))
            .filter(|(slot, pose)| slot.surface.has_content() && self.stack_shows(*pose))
            .collect();
        for (slot, pose) in &resting {
            if slot.mark_level > 0.01 {
                tiles.push((&slot.mark, clipped(self.mark_params(slot, *pose))));
            }
        }
        for (slot, pose) in resting {
            if let Some((label, params)) = self.stack_label_params(slot, pose) {
                tiles.push((&label.tile, clipped(params)));
            }
            tiles.push((&slot.tile, clipped(self.tile_params(slot, pose, false))));
            if let Some((sign, params)) = self.popped_sign_params(slot, pose) {
                tiles.push((sign, clipped(params)));
            }
            if let Some((marker, params)) = self.agents_mark_params(slot, pose) {
                tiles.push((marker, clipped(params)));
            }
            if let Some(params) = self.unread_params(slot, pose) {
                tiles.push((&self.unread_dot, clipped(params)));
            }
            for (badge, params) in self.badge_params(slot, pose).into_iter().flatten() {
                tiles.push((badge, clipped(params)));
            }
            for (name, params) in self.name_params(slot, pose).into_iter().flatten() {
                tiles.push((name, clipped(params)));
            }
            if let Some((band, params)) = self.billing_mark_params(slot, pose) {
                tiles.push((&band.tile, clipped(params)));
            }
            if let Some(params) = self.unlinked_mark_params(slot, pose) {
                tiles.push((&slot.unlinked, clipped(params)));
            }
        }
        for (index, heading) in self.headings.iter().enumerate() {
            let (y, reach) = (heading.place.pose().y, self.layout.heading_h);
            if clip.is_some_and(|(top, bottom)| y + reach < top || y - reach > bottom) {
                continue;
            }
            if let Some((label, params)) = self.heading_params(index, false) {
                tiles.push((&label.tile, clipped(params)));
            }
            let buttons = self.shows_heading_buttons(index);
            if let Some(params) = self.heading_star_params(index, false).filter(|_| buttons) {
                tiles.push((&heading.star, clipped(params)));
            }
            if let Some(params) = self.heading_rule_params(index) {
                tiles.push((&heading.star, clipped(params)));
            }
            if let Some(params) = self.heading_add_params(index, false).filter(|_| buttons) {
                tiles.push((&heading.add, clipped(params)));
            }
        }
        for (edge, fade) in self.scroll.fades.iter().enumerate() {
            if let Some(params) = self.fade_params(edge) {
                tiles.push((fade, params));
            }
        }
        for edge in 0..self.scroll.marks.len() {
            if let Some((label, params)) = self.edge_mark_params(edge) {
                tiles.push((&label.tile, params));
            }
        }
        if let Some(params) = bar.and_then(|strength| self.scroll_bar_params(strength)) {
            tiles.push((&self.scroll.bar, params));
        }
        // (Where the dragged entry begins among the tiles: the settled
        // snow goes by it.)
        let held_from = tiles.len();
        if let Some(slot) = held.and_then(|id| self.slot(id))
            && slot.surface.has_content()
        {
            let pose = slot.motion.pose();
            if slot.mark_level > 0.01 {
                tiles.push((&slot.mark, self.mark_params(slot, pose)));
            }
            if let Some((label, params)) = self.stack_label_params(slot, pose) {
                tiles.push((&label.tile, params));
            }
            tiles.push((&slot.tile, self.tile_params(slot, pose, false)));
            if let Some(sign) = self.popped_sign_params(slot, pose) {
                tiles.push(sign);
            }
            if let Some(marker) = self.agents_mark_params(slot, pose) {
                tiles.push(marker);
            }
            if let Some(params) = self.unread_params(slot, pose) {
                tiles.push((&self.unread_dot, params));
            }
            tiles.extend(self.badge_params(slot, pose).into_iter().flatten());
            tiles.extend(self.name_params(slot, pose).into_iter().flatten());
            if let Some((band, params)) = self.billing_mark_params(slot, pose) {
                tiles.push((&band.tile, params));
            }
            if let Some(params) = self.unlinked_mark_params(slot, pose) {
                tiles.push((&slot.unlinked, params));
            }
        }
        // The button under the stack is part of the stack: a window on
        // its way out of it passes over the button, not under.
        tiles.push((&self.new_button, self.new_button_params()));
        // Windows on their way out lie under the ones that are up, the
        // largest lowest; of those that are up, the nearest to full size is
        // on top.
        let mut windows: Vec<(&Slot, Pose, bool)> = self
            .slots
            .iter()
            .filter(|slot| slot.surface.has_content())
            .filter_map(|slot| {
                let up = self.column_of(slot.session.id).is_some();
                slot.pane.as_ref().map(|pane| (slot, pane.pose(), up))
            })
            .collect();
        // One still on its way in passes over the ones at rest.
        let moving = |slot: &Slot| slot.pane.as_ref().is_some_and(|pane| !pane.placed());
        windows.sort_by(|a, b| {
            a.2.cmp(&b.2).then(if a.2 {
                moving(a.0)
                    .cmp(&moving(b.0))
                    .then(a.1.scale.total_cmp(&b.1.scale))
            } else {
                b.1.scale.total_cmp(&a.1.scale)
            })
        });
        for (slot, pose, up) in windows {
            // Its label goes at once: the next window's is on its way.
            if up && let Some((label, params)) = self.pane_label_params(slot, pose) {
                tiles.push((&label.tile, params));
            }
            let window = self.tile_params(slot, pose, true);
            tiles.push((&slot.pane_tile, window));
            // What was found is lit over the window, and goes where it
            // goes.
            if up
                && let Some(find) = &self.find
                && find.session == slot.session.id
                && find.marked
                && let Some((marks, tile)) = &find.marks
                && marks.has_content()
            {
                tiles.push((
                    tile,
                    TileParams {
                        radius: window.radius,
                        dim: window.dim,
                        ..TileParams::plain(window.center, window.size)
                    },
                ));
            }
            // Over a window whose connection is down, and under whatever
            // window lies over that one.
            if let Some(UnlinkedPane { sign, note }) = self.unlinked_pane_params(slot, pose) {
                tiles.push((&slot.unlinked_pane, sign));
                if let Some((under, label, words)) = note {
                    tiles.push((&slot.unlinked_face, under));
                    tiles.push((&label.tile, words));
                }
            }
            // Across the top of a window whose session the plan does not
            // cover; and over its middle, what holds typing back from it.
            if let Some((under, label, words)) = self.billing_pane_params(slot, pose) {
                tiles.push((&slot.billing_face, under));
                tiles.push((&label.tile, words));
            }
            if let Some(guard) = self.guard_pane_params(slot, pose) {
                tiles.push((&slot.guard_face, guard.face));
                tiles.push((&slot.guard_button, guard.button));
                tiles.push((&guard.label.tile, guard.words));
            }
        }
        for index in 0..self.tags.len() {
            if let Some((tag, params)) = self.tag_params(index) {
                tiles.push((&tag.tile, params));
            }
        }
        // (With every session in a window of its own: why nothing is
        // here.)
        if let Some((away, params)) = self.away_params() {
            tiles.push((&away.tile, params));
        }
        if let Some((readout, params)) = self.usage_params() {
            tiles.push((&readout.tile, params));
        }
        if let Some((bar, params)) = self.find_params() {
            tiles.push((bar, params));
        }
        // What a dictation has heard, at its session's cursor.
        if let Some((panel, params)) = self.dictation_params() {
            tiles.push((panel, params));
        }
        // (Over the bar, if it reaches it: where a link goes is said for
        // as long as the link is pointed at, and must be readable.)
        if let Some((note, params)) = self.link_note_params() {
            tiles.push((&note.tile, params));
        }
        tiles.extend(self.said_tiles().into_iter().flatten());
        self.add_pet_bubble(&mut tiles);
        // Its buttons appear on the preview the pointer is over, cut
        // off where the preview is.
        self.pops.button_begins();
        tiles.extend(
            self.button_tiles()
                .into_iter()
                .map(|(tile, params)| (tile, TileParams { clip, ..params })),
        );
        // A present at rest lies in front of all there is in the window,
        // whatever it covers there, and one that floats is there all the way;
        // one that falls to an edge is over an open panel too, just under the
        // sleigh.
        let (ground, present) = self.present_seen(now, &tiles);
        let present: Vec<santa::present::Look> = (present.into_iter())
            .filter_map(|look| self.present_on_the_drift(Some(look)))
            .collect();
        let [resting, over] = self.present_tiles(&present);
        // The elf peeks out from behind the windows, with the snow; a bird
        // sits in front of them, with what has settled.
        let perched = self.perch_seen(now, &tiles, &present);
        let (bird, elf) = self.perch_tiles(&perched);
        // The snow is behind everything, and the sleigh flies over
        // everything, an open panel too. What has settled lies over the
        // window and under a panel.
        let (settled, cuts) = self.settled_over(now, &tiles, held_from, &mut sooner);
        let settled = self.snowman_among(settled, &tiles);
        let settled = [settled, self.standing_for_valentines(&tiles)].concat();
        let settled = [settled, self.runner_tiles(now)].concat();
        let before_callers = self.in_front_of_callers(&tiles);
        let (calling, caller_cuts) = self.caller_tiles(&before_callers);
        let callers_stage = self.callers_stage(&tiles, &before_callers);
        // (Presents at rest are in their own layer, over what has settled:
        // the first is that layer, and any more come straight after it.)
        let mut resting = resting.into_iter();
        let first = resting.next();
        // (It does not snow at Valentine's: petals are where it would.)
        let (snow, flake_cuts) = match self.valentine() {
            Some(_) => self.petals_behind(&tiles, caller_cuts),
            None => self.snow_behind(&tiles),
        };
        let behind = (elf.into_iter().chain(snow))
            .chain(self.strung_lights(now, &tiles, &mut sooner))
            .chain(self.hung_for_valentines(&tiles))
            .collect();
        // (What is open over a session's window is over them, and over a gift.)
        let [tiles, opened] = self.opened_apart(cuts.of(tiles), &present);
        // (A card is under the gifts, and what flies to it over them.)
        let [cards, flying] = self.card_tiles();
        // (The pet is drawn after those who call, while somebody does.)
        let [tiles, own_pet] = self.pet_apart(tiles);
        let settled = [settled, calling, own_pet].concat();
        let tiles = frame_layers(
            behind,
            tiles,
            settled.into_iter().chain(bird).collect(),
            first,
            // (A present opened is under an open panel, as one at rest
            // is: it carries on there, and goes at its time.)
            resting
                .chain(cards)
                .chain(self.unwrapping_tiles())
                .chain(flying)
                .chain(opened)
                .chain(self.launcher_tiles().into_iter().flatten())
                .chain(self.changes_tiles())
                .chain(self.shelf_tiles())
                // (An open picture, or the preview of one, over that.)
                .chain(self.viewer.tiles(canvas))
                .chain(over)
                .chain(self.nose_glow(now)),
            self.santa_tile(now),
        );
        let clear = BACKGROUND.map(|c| f64::from(c) / 255.0);
        // A frame the same as the one shown is not drawn, unless the
        // window has shown that long enough (see `SHOWN_AT_MOST`).
        if draw_anyway(now, self.last_drawn, animating) {
            self.scene.forget_shown();
        }
        let drawn = self.scene.draw(
            &self.gpu,
            &mut encoder,
            target,
            self.viewport,
            clear,
            &tiles,
            crate::gpu::WindowKind::Main { moving: animating },
            &flake_cuts,
        );
        drop(tiles);
        // (A frame the same as the one shown has nothing in its commands:
        // whatever would have been drawn into a picture counts as a
        // change.)
        if drawn {
            self.gpu.queue.submit([encoder.finish()]);
            self.last_drawn = Some(now);
        }
        // (See `SHOWN_AT_MOST`.)
        if let Some(at) = drawn_anyway_at(self.last_drawn, !drawn, animating) {
            sooner(at);
        }
        self.presents_drawn(ground, present, now);
        self.perch_saw(perched);
        self.callers_saw(callers_stage, before_callers);

        if pulsing && !animating {
            sooner(now + PULSE_INTERVAL);
        }
        // The session list is written from here as well as when sessions
        // report: a change made by hand (a window closed, the layout
        // switched) must not wait for some session to say something.
        self.save_state(false);
        if self.state_dirty {
            sooner(now + Duration::from_secs(1));
        }
        // (One out of sight has no picture because none has been asked of
        // it, and is not waited for.)
        // (Nor is one in a window of its own, whose picture is there.)
        let pictured = |(slot, hidden): (&Slot, &bool)| {
            *hidden || slot.surface.has_content() || self.pops.has(slot.session.id)
        };
        if !self.slots.iter().zip(&hidden).all(pictured) {
            sooner(now + Duration::from_millis(16));
        }
        let info = FrameInfo {
            animating,
            deadline,
            drawn,
        };
        self.last_info = Some(info);
        Ok(info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sleigh_is_the_last_thing_drawn_whatever_else_is() {
        // By name, in the order a frame draws them.
        let window = || vec!["stack", "pet", "session", "labels", "tags"];
        let panel = ["backdrop", "settings"];
        for snow in [vec![], vec!["flake", "flake"]] {
            for settled in [vec![], vec!["bank", "drift", "plow"]] {
                for panel in [&panel[..], &[]] {
                    let panel = || panel.iter().copied();
                    let (snow, settled) = (|| snow.clone(), || settled.clone());
                    let flown =
                        frame_layers(snow(), window(), settled(), None, panel(), Some("sleigh"));
                    assert_eq!(flown.last(), Some(&"sleigh"));
                    assert_eq!(flown.iter().filter(|layer| **layer == "sleigh").count(), 1);
                    // Everything else is as it is without the sleigh,
                    // under it.
                    let without = frame_layers(snow(), window(), settled(), None, panel(), None);
                    assert_eq!(flown[..flown.len() - 1], without[..]);
                    // The falling snow is behind everything. What has
                    // settled, and the plow, come after all there is in
                    // the window: over the sessions' windows and their
                    // shadows, their labels and the tags. A panel and
                    // its backdrop are over that, and under the sleigh
                    // alone.
                    let mut wanted = snow();
                    wanted.extend(window());
                    wanted.extend(settled());
                    wanted.extend(panel());
                    assert_eq!(without, wanted);
                    let at = |name: &str| without.iter().position(|layer| *layer == name);
                    if let Some(bank) = at("bank") {
                        assert!(at("session") < Some(bank) && at("tags") < Some(bank));
                        assert!(at("plow") > Some(bank));
                        assert!(
                            at("backdrop").is_none_or(|backdrop| backdrop > at("plow").unwrap())
                        );
                    }
                }
            }
        }
        // In a window with nothing else in it, too.
        let alone = frame_layers(vec![], vec![], vec![], None, [], Some("sleigh"));
        assert_eq!(alone, ["sleigh"]);
    }

    #[test]
    fn a_present_at_rest_has_a_layer_of_its_own_over_the_window_and_under_a_panel() {
        // By name, in the order a frame draws them.
        let window = || vec!["stack", "session", "title", "tag", "bubble"];
        let frame = |present: Option<(&'static str, bool)>, panel: &[&'static str]| {
            let (resting, over) = present_layers(present);
            let panel = panel.iter().copied().chain(over);
            frame_layers(
                vec!["flake"],
                window(),
                vec!["bank"],
                resting,
                panel,
                Some("sleigh"),
            )
        };
        // At rest: in front of all there is in the window (the tag it
        // may lie on at the bottom too) and of the snow that has settled
        // there, and under a panel.
        assert_eq!(
            frame(Some(("present", false)), &["backdrop", "settings"]),
            [
                "flake", "stack", "session", "title", "tag", "bubble", "bank", "present",
                "backdrop", "settings", "sleigh"
            ]
        );
        // In the air, or opening: over the panel, under the sleigh.
        assert_eq!(
            frame(Some(("present", true)), &["backdrop", "settings"]),
            [
                "flake", "stack", "session", "title", "tag", "bubble", "bank", "backdrop",
                "settings", "present", "sleigh"
            ]
        );
        assert_eq!(frame(Some(("present", true)), &[]).last(), Some(&"sleigh"));
        // It is never one of the window's own tiles, which the snow is
        // kept clear of where they are read: with one or without, they
        // are the same, and the frame is otherwise as it ever was.
        assert_eq!(
            present_layers(Some(("present", false))),
            (Some("present"), None)
        );
        assert_eq!(
            present_layers(Some(("present", true))),
            (None, Some("present"))
        );
        assert_eq!(present_layers::<&str>(None), (None, None));
        for present in [("present", false), ("present", true)] {
            let with: Vec<&str> = frame(Some(present), &["backdrop"])
                .into_iter()
                .filter(|layer| *layer != "present")
                .collect();
            assert_eq!(with, frame(None, &["backdrop"]));
        }
        assert_eq!(
            frame(None, &["backdrop"]),
            [
                "flake", "stack", "session", "title", "tag", "bubble", "bank", "backdrop", "sleigh"
            ]
        );
    }

    /// The main window as frames come at these times (in milliseconds)
    /// after it was first drawn, each the same as the one shown (`still`)
    /// or not, as the app draws it: a frame at each, and one when the
    /// last asked for one, if that is before the next (nothing has
    /// changed then). When each frame that was drawn came; and the window
    /// is left with nothing asked for after the last.
    fn run(frames: &[(u64, bool)], animating: bool) -> Vec<u64> {
        let start = Instant::now();
        let mut drawn = Some(start);
        let mut asked: Option<Instant> = None;
        let mut out = Vec::new();
        let mut frames = (frames.iter())
            .map(|&(ms, still)| (start + Duration::from_millis(ms), still))
            .peekable();
        for _ in 0..1000 {
            let (at, still) = match (frames.peek(), asked) {
                (Some(&(at, _)), Some(due)) if due < at => (due, true),
                (Some(_), _) => frames.next().unwrap(),
                (None, Some(due)) => (due, true),
                (None, None) => return out,
            };
            let draws = animating || !still || draw_anyway(at, drawn, animating);
            if draws {
                drawn = Some(at);
                out.push(at.duration_since(start).as_millis() as u64);
            }
            // (Each frame says anew when the next is due.)
            asked = drawn_anyway_at(drawn, !draws, animating);
        }
        panic!("frames asked for without end");
    }

    #[test]
    fn a_frame_not_drawn_has_the_window_drawn_once_a_second_after_it_last_was() {
        let start = Instant::now();
        // A frame drawn asks for nothing.
        assert_eq!(drawn_anyway_at(Some(start), false, false), None);
        // One not drawn asks for the window to be drawn a second after it
        // last was, whatever it shows then.
        let due = drawn_anyway_at(Some(start), true, false).unwrap();
        assert_eq!(due, start + SHOWN_AT_MOST);
        assert!(!draw_anyway(
            due - Duration::from_millis(1),
            Some(start),
            false
        ));
        assert!(draw_anyway(due, Some(start), false));
        // A window never drawn has nothing shown to doubt.
        assert_eq!(drawn_anyway_at(None, true, false), None);
        assert!(!draw_anyway(due, None, false));

        // A burst of frames the same as the one shown, and then nothing:
        // the window is drawn once, a second after it last was, and then
        // nothing more is asked for.
        let burst: Vec<(u64, bool)> = (1..=6).map(|n| (n * 100, true)).collect();
        assert_eq!(run(&burst, false), [1000]);
        // Frames that differ are drawn as ever, and ask for nothing.
        let busy: Vec<(u64, bool)> = (1..=6).map(|n| (n * 100, false)).collect();
        assert_eq!(run(&busy, false), [100, 200, 300, 400, 500, 600]);
        // A burst after a frame drawn waits on that one.
        let mixed = [(300, false), (400, true), (500, true)];
        assert_eq!(run(&mixed, false), [300, 1300]);
        // Nothing happening: nothing drawn, nothing asked for.
        assert!(run(&[], false).is_empty());
        // However long the burst, the window is never left a second longer
        // than that, and is drawn no more often.
        let long: Vec<(u64, bool)> = (1..=35).map(|n| (n * 100, true)).collect();
        assert_eq!(run(&long, false), [1000, 2000, 3000, 4000]);
        // A frame the same as the one shown, long after the last drawn, is
        // drawn there and then, and asks for nothing more.
        assert_eq!(run(&[(5000, true)], false), [5000]);
    }

    #[test]
    fn while_something_moves_nothing_comes_of_frames_being_the_same() {
        let start = Instant::now();
        let late = start + Duration::from_secs(5);
        assert!(!draw_anyway(late, Some(start), true));
        assert_eq!(drawn_anyway_at(Some(start), true, true), None);
        // Every frame is drawn, as ever, and none more.
        let frames: Vec<(u64, bool)> = (1..=4).map(|n| (n * 16, true)).collect();
        assert_eq!(run(&frames, true), [16, 32, 48, 64]);
    }

    #[test]
    fn previews_come_up_to_date_together_and_with_frames_that_are_drawn_anyway() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut previews = Previews::default();
        // The first is drawn at once.
        assert!(previews.printed(start) && previews.take_due().is_none());
        assert!(previews.are_due(start, Duration::ZERO));
        previews.drawn = Some(start);
        // Others, however many and whenever, when it is time again, which is asked for once.
        for ms in [1, 40, 80, 199] {
            assert!(!previews.printed(at(ms)));
            assert_eq!(previews.take_due(), Some(at(250)));
            assert_eq!(previews.take_due(), None);
            assert!(!previews.are_due(at(ms), PREVIEW_EARLY));
        }
        // A frame that is drawn a little before takes them along; none is asked for then.
        assert!(!previews.printed(at(200)) && previews.are_due(at(200), PREVIEW_EARLY));
        assert!(previews.printed(at(250)));
        // The snow's ten a second have room for them with none of their own.
        assert!(PREVIEW_INTERVAL - PREVIEW_EARLY <= PULSE_INTERVAL * 2);
    }

    use crate::workspace::dictating::tests::workspace;

    /// How often the main window is drawn as the app draws it, for so long, and how often
    /// the frame was another than the one before; and how often each session's picture was.
    fn drawn_for(w: &mut Workspace, to: &wgpu::TextureView, ms: u64) -> (usize, usize, usize) {
        let end = Instant::now() + Duration::from_millis(ms);
        let (mut frames, mut other, mut pictures) = (0, 0, 0);
        let mut due = None;
        while Instant::now() < end {
            let arrived = w.pump();
            if let Some(at) = w.previews_due() {
                due = Some(due.map_or(at, |due: Instant| due.min(at)));
            }
            let now = Instant::now();
            if arrived || due.is_some_and(|at| at <= now) {
                let before: Vec<_> = w.slots.iter().map(|slot| slot.last_draw).collect();
                let info = w.render(to).unwrap();
                let after = w.slots.iter().map(|slot| slot.last_draw);
                pictures += before
                    .into_iter()
                    .zip(after)
                    .filter(|(a, b)| a != b)
                    .count();
                (frames, other) = (frames + 1, other + usize::from(info.drawn));
                due = match info.animating {
                    true => Some(now + Duration::from_millis(16)),
                    false => info.deadline,
                };
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        (frames, other, pictures)
    }

    fn sessions(w: &mut Workspace, count: usize, script: &str) -> Vec<SessionId> {
        let argv = ["/bin/sh", "-c", script].map(str::to_owned).to_vec();
        (0..count)
            .map(|_| {
                let argv = argv.clone();
                w.spawn(Launch::Command { argv, cwd: None }).unwrap()
            })
            .collect()
    }

    #[test]
    fn many_previews_that_print_all_the_time_cost_a_few_frames_a_second() {
        for winter in [false, true] {
            let Some(mut w) = workspace() else { return };
            w.season.keep(winter.then_some(crate::season::Today {
                season: crate::season::Season::Winter,
                day: 10,
            }));
            w.options.config.snow = true;
            // (Whose looks are drawn as they change.)
            w.options.config.pet = false;
            let first = w.stack[0];
            // (Each at its own moments, some thirty times a second.)
            let script = "n=0; while :; do n=$((n+1)); printf '\\r%s' $n; sleep 0.03; done";
            let ids = sessions(&mut w, 6, script);
            w.activate(first);
            let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
            // (They have slid to their places and have their first pictures.)
            drawn_for(&mut w, &to, 1500);
            let (frames, _, pictures) = drawn_for(&mut w, &to, 2000);
            // (Ten a second are the snow's, where it falls.)
            let most = if winter { 30 } else { 14 };
            let what = format!("winter {winter}: {frames} frames in two seconds");
            assert!((6..=most).contains(&frames), "{what}");
            // Each of them goes on being brought up to date, about four times a second.
            let each = pictures / ids.len();
            assert!(
                (5..=11).contains(&each),
                "winter {winter}: {each} each in two seconds"
            );
        }
    }

    #[test]
    fn the_session_that_is_up_is_drawn_as_it_prints() {
        let Some(mut w) = workspace() else { return };
        let script = "n=0; while :; do n=$((n+1)); printf '\\r%s' $n; sleep 0.03; done";
        let ids = sessions(&mut w, 1, script);
        w.activate(ids[0]);
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        drawn_for(&mut w, &to, 700);
        let end = Instant::now() + Duration::from_secs(30);
        for _ in 0..5 {
            let before = w.slot(ids[0]).unwrap().last_draw;
            while w.slot(ids[0]).unwrap().last_draw == before {
                // (The previews have just been drawn, which is nothing to it.)
                w.previews.drawn = Some(Instant::now());
                if w.pump() {
                    w.render(&to).unwrap();
                }
                assert!(Instant::now() < end, "what it prints is not drawn");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[test]
    fn a_preview_that_comes_into_sight_is_up_to_date_at_once() {
        let Some(mut w) = workspace() else { return };
        let ids = sessions(&mut w, 1, "echo hello; sleep 100");
        let first = w.stack.iter().copied().find(|id| *id != ids[0]).unwrap();
        w.activate(first);
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        drawn_for(&mut w, &to, 800);
        // Just drawn, with all the others: something printed waits.
        w.previews.drawn = Some(Instant::now());
        let slot = w.slot_mut(ids[0]).unwrap();
        slot.session.invalidate();
        let before = slot.last_draw;
        w.render(&to).unwrap();
        assert_eq!(w.slot(ids[0]).unwrap().last_draw, before);
        // Out of sight a moment ago, it does not.
        w.slot_mut(ids[0]).unwrap().in_sight = false;
        w.render(&to).unwrap();
        assert!(w.slot(ids[0]).unwrap().last_draw > before);
    }

    #[test]
    fn the_snow_hangs_still_in_low_power_mode_and_nothing_is_drawn_for_it() {
        let Some(mut w) = workspace() else { return };
        w.season.keep(Some(crate::season::Today {
            season: crate::season::Season::Winter,
            day: 10,
        }));
        w.options.config.snow = true;
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        w.render(&to).unwrap();
        assert!(w.in_winter());
        let falls = |w: &mut Workspace, now: Instant| w.let_it_snow(now).is_some();
        let now = Instant::now();
        assert!(falls(&mut w, now));
        w.low_power = true;
        let still = w.snow.clock().fallen();
        for s in 1..20 {
            assert!(!falls(&mut w, now + Duration::from_secs(s)));
        }
        assert_eq!(w.snow.clock().fallen(), still);
        // The flakes there are stay where they are.
        assert!(w.snowing() && !w.snow_tiles.is_empty());
        // And fall on from there.
        w.low_power = false;
        let later = now + Duration::from_secs(30);
        assert!(falls(&mut w, later) && falls(&mut w, later + Duration::from_millis(200)));
        assert!(w.snow.clock().fallen() > still && w.snow.clock().fallen() < still + 2.0);
    }

    /// The app's loop as `app.rs` has it: a deadline that a frame overwrites and what waits
    /// lowers, a window that is not drawn while it is covered.
    struct Loop {
        due: Option<Instant>,
        ask: bool,
        covered: bool,
        woke: usize,
        frames: usize,
    }

    impl Loop {
        fn new() -> Self {
            Loop {
                due: None,
                ask: true,
                covered: false,
                woke: 0,
                frames: 0,
            }
        }

        fn cover(&mut self, w: &mut Workspace, covered: bool) {
            self.covered = covered;
            w.set_window_visible(!covered);
            if !covered {
                w.forget_shown();
                self.ask = true;
            }
        }

        fn turn(&mut self, w: &mut Workspace, to: &wgpu::TextureView) -> Option<FrameInfo> {
            if self.due.is_some_and(|at| at <= Instant::now()) {
                self.due = None;
                self.ask = true;
                self.woke += 1;
            }
            self.ask |= w.pump();
            if let Some(at) = w.previews_due() {
                self.due = Some(self.due.map_or(at, |due| due.min(at)));
            }
            let mut out = None;
            if std::mem::take(&mut self.ask) && !self.covered {
                let info = w.render(to).unwrap();
                self.frames += 1;
                self.due = info.deadline;
                self.ask = info.animating;
                out = Some(info);
            }
            std::thread::sleep(Duration::from_millis(1));
            out
        }

        fn run(&mut self, w: &mut Workspace, to: &wgpu::TextureView, ms: u64) {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                self.turn(w, to);
            }
        }
    }

    /// Every session that can be seen in the main window shows the last it printed.
    fn stale(w: &Workspace) -> Vec<SessionId> {
        w.slots
            .iter()
            .filter(|slot| !w.out_of_sight(slot) && !w.pops.has(slot.session.id))
            .filter(|slot| slot.session.needs_frame() || !slot.surface.has_content())
            .map(|slot| slot.session.id)
            .collect()
    }

    fn winter(w: &mut Workspace) {
        w.season.keep(Some(crate::season::Today {
            season: crate::season::Season::Winter,
            day: 10,
        }));
        w.options.config.snow = true;
        w.options.config.pet = false;
    }

    /// (That a preview is drawn with no other reason for a frame, the snow's say, is for
    /// `the_last_word_of_a_preview…`.)
    #[test]
    fn nothing_is_left_stale_whatever_is_done_to_the_window_meanwhile() {
        for (seed, cold) in [(1u32, false), (2, true)] {
            let Some(mut w) = workspace() else { return };
            w.options.config.pet = false;
            if cold {
                winter(&mut w);
            }
            let script = "n=$$; i=0; while [ $i -lt 50 ]; do i=$((i+1)); \
                 printf '\\033]0;title %s\\a\\033[?2026h%s ' $i $i; printf 'x\\033[?2026l\\r\\n'; \
                 sleep 0.0$((n % 6 + 1)); n=$((n * 7 + 3)); n=$((n % 9973)); done; \
                 printf 'the end'; sleep 100";
            let ids = sessions(&mut w, 5, script);
            let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
            let mut app = Loop::new();
            let mut x = seed;
            let mut next = |below: u32| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 16) % below
            };
            let end = Instant::now() + Duration::from_millis(2600);
            let mut done = Vec::new();
            while Instant::now() < end {
                app.run(&mut w, &to, u64::from(next(130)));
                let ids: Vec<_> = w.slots.iter().map(|slot| slot.session.id).collect();
                let id = ids[next(ids.len() as u32) as usize];
                let what = next(8);
                done.push((what, id));
                match what {
                    0 | 1 => w.activate(id),
                    2 => w.toggle_split(),
                    3 => app.cover(&mut w, true),
                    4 => app.cover(&mut w, false),
                    5 => {
                        if w.pops.has(id) {
                            w.pop_in(id);
                        } else {
                            let _ = w.pop_out(id, (600, 400), 1.0, 0.0).unwrap();
                        }
                    }
                    6 => {
                        let size = [(800, 600), (1200, 700), (500, 900)][next(3) as usize];
                        w.set_viewport(size, 1.0, 0.0).unwrap();
                        w.forget_shown();
                        w.set_viewport((800, 600), 1.0, 0.0).unwrap();
                        app.ask = true;
                    }
                    _ => w.forget_shown(),
                }
                app.ask = true;
            }
            for id in w.popouts() {
                w.pop_in(id);
            }
            app.cover(&mut w, false);
            // (They have all said their last, which takes a slow Mac a while.)
            let ended = |w: &Workspace| {
                let said = |id| w.slot(id).is_some_and(|s| s.session.title() == "title 50");
                ids.iter().all(|id| said(*id))
            };
            let end = Instant::now() + Duration::from_secs(60);
            while !ended(&w) {
                app.run(&mut w, &to, 100);
                assert!(Instant::now() < end, "they are not done");
            }
            app.run(&mut w, &to, 1500);
            let left = stale(&w);
            assert!(
                left.is_empty(),
                "{left:?} stale, seed {seed}, after {done:?}"
            );
        }
    }

    #[test]
    fn covered_the_app_does_not_wake_for_previews() {
        let Some(mut w) = workspace() else { return };
        winter(&mut w);
        let first = w.stack[0];
        let script = "n=0; while :; do n=$((n+1)); printf '\\r%s' $n; sleep 0.02; done";
        sessions(&mut w, 4, script);
        w.activate(first);
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        let mut app = Loop::new();
        app.run(&mut w, &to, 800);
        // The system has covered it, and the app has not been told yet.
        app.covered = true;
        app.woke = 0;
        app.run(&mut w, &to, 1000);
        assert!(app.woke <= 6, "{}", app.woke);
        app.cover(&mut w, true);
        app.run(&mut w, &to, 50);
        app.woke = 0;
        app.run(&mut w, &to, 2000);
        assert!(app.woke <= 1, "{}", app.woke);
        // Seen again, all is up to date in a beat.
        app.cover(&mut w, false);
        let seen = Instant::now();
        app.turn(&mut w, &to);
        while w
            .slots
            .iter()
            .any(|slot| slot.last_draw.is_none_or(|at| at < seen) && slot.session.id != first)
        {
            app.turn(&mut w, &to);
            assert!(seen.elapsed() < Duration::from_secs(5));
        }
    }

    /// In Low Power Mode the flakes hang, and all that lies goes on lying: it is no thaw.
    #[test]
    fn what_lies_goes_on_lying_in_low_power_mode_and_the_plow_drives_on() {
        let Some(mut w) = workspace() else { return };
        winter(&mut w);
        w.set_viewport((1200, 800), 1.0, 28.0).unwrap();
        w.snow.put(crate::snow::Clock::at(1, 3836.0));
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        let lies = |w: &Workspace| {
            let all = w.describe();
            let line = all.iter().find(|line| line.starts_with("drift:")).unwrap();
            let drew = line.split("the last frame drew: ").nth(1);
            drew.unwrap_or("").to_owned()
        };
        let lights = |w: &Workspace| {
            let mut next = None;
            let hang = w.strung_lights(Instant::now(), &[], &mut |at| next = Some(at));
            (hang.len(), next.is_some())
        };
        w.render(&to).unwrap();
        w.render(&to).unwrap();
        let before = lies(&w);
        assert!(!before.contains(" 0 of "), "{before}");
        let (hang, asks) = lights(&w);
        assert!(hang > 0 && !asks);
        // (Not by way of `pump`, which asks what the system said: nothing did here.)
        w.low_power = true;
        for _ in 0..3 {
            w.render(&to).unwrap();
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(lies(&w), before);
        // The lights have no frames of the snow's to go by now, and ask for their own.
        assert_eq!(lights(&w), (hang, true));
        // A plow that is on its way when the mode comes drives on.
        w.low_power = false;
        w.render(&to).unwrap();
        w.plow_command("go").unwrap();
        w.render(&to).unwrap();
        assert!(w.settling.plowing());
        w.low_power = true;
        for _ in 0..5 {
            let info = w.render(&to).unwrap();
            assert!(w.settling.plowing());
            let soon = Instant::now() + Duration::from_secs(1);
            assert!(info.animating || info.deadline.is_some_and(|at| at < soon));
            std::thread::sleep(Duration::from_millis(30));
        }
        // Covered, there is none of it, as ever.
        w.set_window_visible(false);
        w.let_it_snow(Instant::now());
        assert!(!crate::snow::drift::falling(w.snow.clock()));
    }

    #[test]
    fn a_preview_caught_in_the_middle_of_an_update_is_drawn_as_soon_as_that_ends() {
        let Some(mut w) = workspace() else { return };
        w.options.config.pet = false;
        let first = w.stack[0];
        let dir = std::env::temp_dir().join(format!("hexcode-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.display();
        let script = format!(
            "printf one; until [ -e '{there}/a' ]; do sleep 0.02; done; \
             printf '\\033[?2026h two'; until [ -e '{there}/b' ]; do sleep 0.02; done; \
             printf ' three\\033[?2026l'; sleep 100"
        );
        let id = sessions(&mut w, 1, &script)[0];
        w.activate(first);
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        drawn_for(&mut w, &to, 700);
        let holds = |w: &mut Workspace, wanted: bool| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                // (The previews have just been drawn, whenever this is.)
                w.previews.drawn = Some(Instant::now());
                let asked = w.pump();
                if w.slot(id).unwrap().session.holds_its_output() == wanted {
                    return asked;
                }
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        std::fs::write(dir.join("a"), "").unwrap();
        holds(&mut w, true);
        let before = w.slot(id).unwrap().last_draw;
        // Its turn comes in the middle: nothing of it is drawn.
        w.previews.drawn = None;
        w.render(&to).unwrap();
        assert!(w.slot(id).unwrap().owed);
        assert_eq!(w.slot(id).unwrap().last_draw, before);
        // Let go, it asks for a frame there and then, and is in it.
        std::fs::write(dir.join("b"), "").unwrap();
        assert!(holds(&mut w, false));
        w.render(&to).unwrap();
        let slot = w.slot(id).unwrap();
        assert!(!slot.owed && slot.last_draw > before);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_second_pane_is_drawn_as_it_prints() {
        let Some(mut w) = workspace() else { return };
        w.options.config.pet = false;
        let first = w.stack[0];
        let ids = sessions(&mut w, 1, "echo hello; sleep 100");
        w.activate(ids[0]);
        if !w.split {
            w.toggle_split();
        }
        w.activate(first);
        let up = [w.active, w.second];
        assert!(w.split && up.contains(&Some(ids[0])) && up.contains(&Some(first)));
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        drawn_for(&mut w, &to, 700);
        // The previews have just been drawn, which is nothing to it.
        w.previews.drawn = Some(Instant::now());
        let slot = w.slot_mut(ids[0]).unwrap();
        slot.session.invalidate();
        let before = slot.last_draw;
        w.render(&to).unwrap();
        assert!(w.slot(ids[0]).unwrap().last_draw > before);
    }

    /// One preview prints a last word just after all were drawn, and nothing else happens: the
    /// wake-up that `pump` asks for is all that can have it drawn.
    #[test]
    fn the_last_word_of_a_preview_is_drawn_with_nothing_else_to_draw_it() {
        let Some(mut w) = workspace() else { return };
        w.options.config.pet = false;
        // (Whatever month it is: the snow's frames would have it drawn.)
        w.season.keep(None);
        w.options.config.snow = false;
        let first = w.stack[0];
        let dir = std::env::temp_dir().join(format!("hexcode-last-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.display();
        let script = format!(
            "printf one; until [ -e '{there}/a' ]; do sleep 0.02; done; printf ' last'; sleep 100"
        );
        let id = sessions(&mut w, 1, &script)[0];
        w.activate(first);
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        let mut app = Loop::new();
        // (Until it has its first picture, and nothing asks for a frame any more.)
        let end = Instant::now() + Duration::from_secs(30);
        while app.ask || app.due.is_some() || !w.slot(id).unwrap().surface.has_content() {
            app.turn(&mut w, &to);
            assert!(Instant::now() < end, "it never came to rest");
        }
        let before = w.slot(id).unwrap().last_draw;
        std::fs::write(dir.join("a"), "").unwrap();
        while !w.slot(id).unwrap().session.needs_frame() && w.slot(id).unwrap().last_draw == before
        {
            // (All were drawn a moment ago, whenever it comes.)
            w.previews.drawn = Some(Instant::now());
            app.turn(&mut w, &to);
            assert!(Instant::now() < end, "it said nothing");
        }
        assert_eq!(w.slot(id).unwrap().last_draw, before, "it was to wait");
        let end = Instant::now() + Duration::from_secs(5);
        while w.slot(id).unwrap().last_draw == before {
            app.turn(&mut w, &to);
            assert!(Instant::now() < end, "its last word is not shown");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
