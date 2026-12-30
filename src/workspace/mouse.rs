//! The pointer: what it is over, what a click does, scrolling, and the
//! links it is on.
//!
//! What is under a point is decided in one place, `hover_at`, in the order
//! things lie over one another; what lights up under the pointer and what
//! a click is on both go by it. A press is offered in turn to whatever
//! may have it (`mouse_button`): the sleigh as it flies over all of it, an
//! open picture, a panel, the title bar, a present, what is on the stage, and last the terminal, where the
//! program has it if it asked for the mouse and text is selected if not.
//!
//! A press on a link in the terminal is kept back until it is plain
//! whether it is a click or the beginning of a selection (see `links`),
//! and so links are here too, with the note that says where one goes.

use super::*;
use crate::links::Link;

/// Clicks on the stack are ignored for this long after one swapped the
/// active session, while the stack rearranges.
const SWAP_GUARD: Duration = Duration::from_millis(400);
/// Headings that went elsewhere by themselves are not clicked for so long, unless the
/// pointer is moved so far, in points: it was brought to something else.
const STIRRED: Duration = Duration::from_millis(1200);
const BROUGHT: f32 = 4.0;
/// The buttons of a heading that shows them only while it is pointed at are none until
/// they have been seen for so long: whoever clicks at once has clicked its name.
const SEEN: Duration = Duration::from_millis(150);
/// A button of a heading that is clicked again within so long, with the pointer where it
/// was, is the one that was clicked, wherever that has gone.
const AGAIN: Duration = Duration::from_millis(2500);

/// Which part of a heading the pointer was brought to: its name (0), its star (1) or its
/// button (2). A click may have the headings go elsewhere, and the second of two would be
/// on whatever came under the pointer: another project's button, say.
#[derive(Debug, Default)]
pub(super) struct Aim {
    on: Option<Part>,
    at: Vec2,
    /// When the headings last went elsewhere by themselves.
    pub(super) moved: Option<Instant>,
    /// The heading that is drawn as pointed at, and since when.
    shown: Option<(HeadingKey, Instant)>,
    /// The star or button that was clicked last, where, and when.
    clicked: Option<(Part, Vec2, Instant)>,
    /// How far the user has had the stack go by under the pointer since that, or since it
    /// went elsewhere by itself.
    by_hand: f32,
}

impl Aim {
    /// The headings have gone elsewhere by themselves.
    pub(super) fn stirred(&mut self) {
        (self.moved, self.by_hand) = (Some(Instant::now()), 0.0);
    }
}

type Part = (HeadingKey, u8);
/// Two presses on the title bar this close together, in time and in
/// points, are a double click.
pub(super) const DOUBLE_CLICK: Duration = Duration::from_millis(500);
pub(super) const DOUBLE_CLICK_REACH: f32 = 4.0;
/// A click this soon after the window came to the front is the click that
/// brought it there, which was not aimed at a link.
pub(super) const FOCUS_GUARD: Duration = Duration::from_millis(300);

/// How long after a click on a file's path the file is opened: not at
/// once, because a second click then means the word is being selected
/// and nothing is to be opened at all.
pub(super) const FILE_OPEN_AFTER: Duration = Duration::from_millis(300);

/// Whether a point is on a flat tile, its border included.
pub(super) fn on_tile(at: Vec2, tile: &TileParams) -> bool {
    let reach = tile.size / 2.0 + Vec2::splat(tile.border_width);
    (at - tile.center.truncate()).abs().cmple(reach).all()
}

/// How far one notch of a mouse wheel scrolls the stack, in points.
const WHEEL_STEP: f32 = 56.0;

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hover {
    None,
    Stack(SessionId),
    StackClose(SessionId),
    /// On the button under that one, which pops the preview's session out
    /// into a window of its own, or brings it back from one.
    StackPop(SessionId),
    /// On the full-size window that does not have focus.
    Pane(SessionId),
    NewButton,
    /// One of the tags above the active window, or the one under it.
    Tag(usize),
    /// The heading over a project's sessions in the stack, the star
    /// before it and the button at its end.
    Heading(usize),
    HeadingStar(usize),
    HeadingAdd(usize),
    /// The pet above the stack, and its bubble.
    Pet,
    PetBubble,
    /// A machine's figures in the usage readout, which say more while
    /// pointed at. Not a button: a click there is nobody's.
    Usage(usize),
    /// The marker at the top (0) or bottom (1) edge of a scrolled stack.
    EdgeMark(usize),
    /// The find bar: its field or one of its buttons.
    Find(search::Part),
    /// What holds typing back from a session, over its window; and the
    /// button in it that lets typing through.
    Guard(SessionId),
    GuardButton(SessionId),
}

fn point_in_quad(p: Vec2, quad: &[Vec2; 4]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let cross = (b - a).perp_dot(p - a);
        if cross != 0.0 {
            if sign != 0.0 && cross.signum() != sign {
                return false;
            }
            sign = cross.signum();
        }
    }
    true
}

impl Workspace {
    /// What is under a point, buttons first.
    pub(super) fn hover_at(&self, point: Vec2) -> Hover {
        let panes: Vec<(SessionId, &Slot, Pose, [Vec2; 4])> = [self.active, self.second]
            .into_iter()
            .flatten()
            .filter_map(|id| self.slot(id).map(|slot| (id, slot)))
            .filter_map(|(id, slot)| {
                let pose = self.shown_pose(slot)?;
                let params = self.tile_params(slot, pose, true);
                Some((id, slot, pose, Scene::corners(self.viewport, &params)))
            })
            .collect();

        // A present at rest lies over whatever it came down on (the tag
        // under a window, it may be): the pointer on it is on nothing
        // under it, and nothing under it lights up.
        if self.present_under(point).is_some() {
            return Hover::None;
        }
        // The pet's bubble lies over whatever it reaches, and the pet over
        // the reach of the buttons beside it: they are asked first.
        if let Some(pet) = self.pet_at(point) {
            return pet;
        }
        // The find bar lies over the window it is in.
        if let Some(part) = self.find_at(point) {
            return Hover::Find(part);
        }
        // Buttons win over what they sit on: the tags, then a preview's.
        for index in 0..self.tags.len() {
            // The version is not a button.
            if index != VERSION_TAG
                && let Some((_, params)) = self.tag_params(index)
                && point_in_quad(point, &Scene::corners(self.viewport, &params))
            {
                return Hover::Tag(index);
            }
        }
        for edge in 0..self.scroll.marks.len() {
            if let Some((_, params)) = self.edge_mark_params(edge)
                && point_in_quad(point, &Scene::corners(self.viewport, &params))
            {
                return Hover::EdgeMark(edge);
            }
        }
        // Of a stack that is scrolled, only what can be seen can be
        // pointed at.
        let in_stack = self.in_stack_view(point.y);
        // The buttons of the preview under the pointer.
        if let Some(button) = self.button_at(point, in_stack) {
            return button;
        }

        // What holds typing back lies over the middle of its window: a
        // click on its button lets typing through, and one beside the
        // button is nobody's.
        for (id, slot, pose, _) in &panes {
            if let Some(guard) = self.guard_pane_params(slot, *pose) {
                if on_tile(point, &guard.button) {
                    return Hover::GuardButton(*id);
                }
                if on_tile(point, &guard.face) {
                    return Hover::Guard(*id);
                }
            }
        }

        // Full-size windows.
        for (id, _, _, quad) in &panes {
            if !point_in_quad(point, quad) {
                continue;
            }
            // The window without focus takes it on a click anywhere.
            return if Some(*id) == self.active {
                Hover::None
            } else {
                Hover::Pane(*id)
            };
        }

        // Headings: the star and the button at the ends (with a little
        // room around them, as they are small), then the name.
        let headings = if in_stack { self.headings.len() } else { 0 };
        for index in 0..headings {
            // (What is over one half of the column is not the other's.)
            if self.is_half(index)
                && let Some((left, width)) = self.rows.spans.get(index)
                && (point.x - (left + width / 2.0)).abs() > (width + self.layout.pair_gap) / 2.0
            {
                continue;
            }
            // (A button half out of sight is not one to press.)
            if let Some(star) = self.heading_star_params(index, true) {
                let reach = star.size.x * 0.7;
                if (point.x - star.center.x).abs() <= reach
                    && (point.y - star.center.y).abs() <= reach
                    && self.in_stack_view(star.center.y)
                {
                    return Hover::HeadingStar(index);
                }
            }
            let Some(button) = self.heading_add_params(index, true) else {
                continue;
            };
            // (A machine's button has a project's close under it: a
            // point between the two is on the nearer.)
            let next = self
                .heading_add_params(index + 1, true)
                .map(|next| next.center.truncate());
            let at = button.center.truncate();
            if sections::on_button(point, at, button.size.x * 0.9, next)
                && self.in_stack_view(button.center.y)
            {
                return Hover::HeadingAdd(index);
            }
            // (A machine's heading does nothing but for its button.)
            if self.headings[index].project().is_some()
                && let Some((_, params)) = self.heading_params(index, true)
                && point_in_quad(point, &Scene::corners(self.viewport, &params))
            {
                return Hover::Heading(index);
            }
        }
        for &id in self.stack.iter().filter(|_| in_stack) {
            let Some(slot) = self.slot(id) else { continue };
            // Where the entry is heading, so clicks land on what the stack
            // will show once it stops moving.
            let pose = slot.motion.target();
            let quad = Scene::corners(self.viewport, &self.tile_params(slot, pose, false));
            let on_label = self
                .stack_label_params(slot, pose)
                .is_some_and(|(_, params)| {
                    // Only the part of the label under the preview counts: the
                    // label's texture is wider than a narrow preview.
                    let corners = Scene::corners(self.viewport, &params);
                    let left = pose.x - self.layout.tile.0 * pose.scale / 2.0 - self.rows.lead;
                    let right = left + self.rows.cell_w;
                    point_in_quad(point, &corners) && point.x <= right
                });
            if point_in_quad(point, &quad) || on_label {
                return Hover::Stack(id);
            }
        }
        if point_in_quad(
            point,
            &Scene::corners(self.viewport, &self.new_button_params()),
        ) {
            return Hover::NewButton;
        }
        // Last, as it is only read: whatever can be clicked comes first.
        if let Some(index) = self.usage_at(point) {
            return Hover::Usage(index);
        }
        Hover::None
    }

    /// What the note about the link pointed at should say, if a note is
    /// called for: the link's text is not its target.
    pub(super) fn link_note_wanted(&self) -> Option<String> {
        let link = self.pointer_link()?;
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let room = (self.layout.tile.0 - 12.0 * self.scale) / cell.max(1.0);
        copying::link_note(link, room as usize)
    }

    /// Where the note about a link sits: in the bottom-left corner of the
    /// focused terminal, or the top-left one when the pointer is down by
    /// where the note would be.
    pub(super) fn link_note_params(&self) -> Option<(&Label, TileParams)> {
        let note = self.link_note.as_ref()?;
        let l = &self.layout;
        let pose = self.active_pose();
        let size =
            Vec2::new(note.surface.width() as f32, note.surface.height() as f32) * l.label_scale;
        let tile = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let inset = 6.0 * self.scale;
        let bottom = pose.y + tile.y / 2.0 - inset - size.y / 2.0;
        let top = pose.y - tile.y / 2.0 + inset + size.y / 2.0;
        let crowded = self.mouse.y > bottom - 2.5 * size.y;
        let center = Vec2::new(
            pose.x - tile.x / 2.0 + inset + size.x / 2.0,
            if crowded { top } else { bottom },
        );
        Some((
            note,
            TileParams {
                radius: 4.0 * self.scale,
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    /// Position within the active terminal's texture, if the pointer is on
    /// it (or `clamp` is set, for drags that left it).
    pub(super) fn active_point(&self, point: Vec2, clamp: bool) -> Option<Vec2> {
        let slot = self.slot(self.active?)?;
        self.shown_pose(slot)?;
        let size = Vec2::new(self.layout.tile.0, self.layout.tile.1);
        let (cx, cy) = self.layout.centers[usize::from(self.split && self.focus_right)];
        let origin = Vec2::new(cx, cy) - size / 2.0;
        let local = point - origin;
        let inside = local.cmpge(Vec2::ZERO).all() && local.cmplt(size).all();
        if inside {
            Some(local)
        } else if clamp {
            Some(local.clamp(Vec2::ZERO, size - Vec2::ONE))
        } else {
            None
        }
    }

    /// The pointer moved. Returns true if what it is over changed and the
    /// scene should be redrawn.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        self.mouse = Vec2::new(x, y);
        self.mouse_inside = true;
        // (Gone from what was clicked, or from where it was as the stack moved, and back
        // again, it is on what is there.)
        let gone = |at: Vec2| self.mouse.distance(at) > BROUGHT * self.scale;
        let left = self
            .aim
            .clicked
            .as_ref()
            .is_some_and(|(_, at, _)| gone(*at));
        let brought = gone(self.aim.at);
        if left {
            self.aim.clicked = None;
        }
        if brought {
            self.aim.moved = None;
        }
        // Someone is about: a pet that was asleep wakes, to be drawn so.
        let woke = self.pet_input();
        // (A bird sitting near is startled, and flies: a frame for that.)
        let woke = woke | self.perch_noticed();
        // Under an open picture the pointer is on nothing: what it was
        // on when the picture opened is let go, once.
        if self.viewer_over(crate::popout::Win::Main) {
            self.mouse_inside = false;
            let dragged = self.viewer_dragged(crate::popout::Win::Main, self.mouse);
            let was_on = self.hover != Hover::None || self.pointer_link().is_some();
            return woke || dragged || was_on;
        }
        if self.changes_dragged() {
            return true;
        }
        if self.panel_open() {
            let cell = self.launcher_cell(self.mouse);
            let changed = self.panel_hover(cell);
            self.launcher_dirty |= changed;
            return changed || woke;
        }
        if let Some(mut drag) = self.drag {
            // Far enough to mean it: the entry now follows the pointer.
            if !drag.moved && self.mouse.distance(drag.from) > 5.0 * self.scale {
                drag.moved = true;
                self.drag = Some(drag);
                self.hover = Hover::None;
            }
            if drag.moved {
                self.place_dragged(drag);
            }
            return true;
        }
        // A press kept back on a link: still a click, or by now a drag.
        let mut relinked = false;
        if self.clicks.holding() {
            if self.held_in != self.active {
                self.clicks.cancel();
            } else {
                let hover = self.hover_at(self.mouse);
                relinked = self.point_links(hover, false);
                let link = self.pointer_link().cloned();
                let slop = links::CLICK_SLOP * self.scale;
                match self.clicks.moved(self.mouse.into(), slop, link.as_ref()) {
                    links::Moved::Waiting => return woke || relinked,
                    links::Moved::Deliver(from) => {
                        self.terminal_press(MouseButton::Left, from.into(), false);
                    }
                    links::Moved::Free => {}
                }
            }
        }
        let mods = self.mods;
        let button = self.mouse_held.last().copied();
        if self.selecting {
            if let Some(local) = self.active_point(self.mouse, true)
                && let Some(slot) = self.active_slot_mut()
            {
                slot.session.select_drag(local.x, local.y);
            }
            return true;
        }
        let guard_on = self.options.config.billing_guard;
        if let Some(local) = self.active_point(self.mouse, self.mouse_captured)
            && let Some(slot) = self.active_slot_mut()
        {
            // A held button travels with the motion, or programs see a
            // plain move instead of a drag.
            let leave = slot.leave(guard_on, Sent::Passing);
            slot.session.mouse(
                MouseInput {
                    action: MouseAction::Motion,
                    button,
                    mods,
                    x: local.x,
                    y: local.y,
                },
                leave,
            );
        }
        let now = Instant::now();
        self.take_aim(self.hover_at(self.mouse), now);
        let (hover, _) = self.under_the_pointer(now);
        let changed = hover != self.hover;
        self.hover = hover;
        let linked = self.point_links(hover, false);
        // (The pointer coming to a picture's path is what its preview
        // comes of.)
        let stirred = self.viewer_stirred(crate::popout::Win::Main);
        changed || woke || linked || relinked || stirred
    }

    // ---- links ---------------------------------------------------------

    /// Where the pointer is in the focused terminal, if it is somewhere a
    /// link could be clicked: on the terminal itself, with nothing lying
    /// over it there and nothing being dragged.
    fn link_point(&self, hover: Hover) -> Option<Vec2> {
        let clear = hover == Hover::None && !self.over_what_lies();
        let idle = self.mouse_inside
            && !self.panel_open()
            && self.drag.is_none()
            && !self.selecting
            && !self.mouse_captured;
        if clear && idle && !self.under_sign(self.mouse) {
            self.active_point(self.mouse, false)
        } else {
            None
        }
    }

    /// Whether `at` is on the sign of no connection over the focused
    /// window, or on its note: what they hide is not to be clicked.
    fn under_sign(&self, at: Vec2) -> bool {
        let Some(slot) = self.active.and_then(|id| self.slot(id)) else {
            return false;
        };
        let Some(UnlinkedPane { sign, note }) = self.unlinked_pane_params(slot, self.active_pose())
        else {
            return false;
        };
        on_tile(at, &sign) || note.is_some_and(|(under, ..)| on_tile(at, &under))
    }

    /// Tell the terminals where the pointer is, as far as links go: the
    /// focused one alone can have it. Returns whether the link under the
    /// pointer changed. With `fresh`, the link is looked for again even if
    /// the pointer has not moved.
    pub(super) fn point_links(&mut self, hover: Hover, fresh: bool) -> bool {
        let at = self.link_point(hover).map(<(f32, f32)>::from);
        let active = self.active;
        let mut changed = false;
        for slot in &mut self.slots {
            // (The pointer in a session's own window is that window's.)
            if self.pops.has(slot.session.id) {
                continue;
            }
            let at = at.filter(|_| Some(slot.session.id) == active);
            if at.is_some() {
                slot.session.set_file_bases(slot.file_bases());
            }
            changed |= slot.session.point_at(at, fresh);
        }
        changed
    }

    /// The link under the pointer.
    pub(super) fn pointer_link(&self) -> Option<&Link> {
        self.slot(self.active?)?.session.pointer_link()
    }

    /// The link under the pointer, as things are at this moment.
    pub(super) fn link_under_pointer(&mut self, fresh: bool) -> Option<Link> {
        let hover = self.hover_at(self.mouse);
        self.point_links(hover, fresh);
        self.pointer_link().cloned()
    }

    /// Whether the pointer is on a link, to be shown as a pointing hand.
    pub fn over_link(&self) -> bool {
        self.pointer_link().is_some() || self.viewer.points_at_link(crate::popout::Win::Main)
    }

    /// The links clicked since this was last asked, for the host to open.
    pub fn take_links(&mut self) -> Vec<String> {
        std::mem::take(&mut self.links_out)
    }

    /// The files whose paths were clicked since this was last asked, for
    /// the host to open, and the editor to open them in if one is set.
    pub fn take_files(&mut self) -> (Vec<links::FileTarget>, Option<String>) {
        let files = std::mem::take(&mut self.files_out);
        let editor = self
            .options
            .config
            .editor
            .clone()
            .filter(|_| !files.is_empty());
        (files, editor)
    }

    /// The left button went down in the focused terminal. On a link the
    /// press is kept back, to see whether it is a click.
    fn press_link(&mut self, button: MouseButton) -> links::Press {
        if button != MouseButton::Left || self.active_point(self.mouse, false).is_none() {
            return links::Press::Ordinary;
        }
        // The click that brings the window to the front opens nothing.
        let now = Instant::now();
        let arriving = self
            .focused_at
            .is_some_and(|at| now.duration_since(at) < FOCUS_GUARD);
        self.link_under_pointer(true);
        if let Some(slot) = self.active_slot_mut() {
            slot.session.seek_at_press();
        }
        let link = self.pointer_link().cloned().filter(|_| !arriving);
        let shift = self.mods.contains(Mods::SHIFT);
        let slop = links::CLICK_SLOP * self.scale;
        let press = self
            .clicks
            .press(now, self.mouse.into(), slop, link.as_ref(), shift);
        if press == links::Press::Held {
            self.held_in = self.active;
        }
        if press == links::Press::Twice {
            // A double click selects the word: the file its first click
            // was on is not opened.
            self.file_pending = None;
        }
        press
    }

    /// The left button came up with a press kept back on a link. Returns
    /// true if that was all there was to it: the link was clicked and is
    /// to be opened, and nothing goes to the terminal.
    fn release_link(&mut self) -> bool {
        if self.held_in != self.active || self.panel_open() {
            self.clicks.cancel();
            return true;
        }
        let link = self.link_under_pointer(true);
        let shift = self.mods.contains(Mods::SHIFT);
        let slop = links::CLICK_SLOP * self.scale;
        let now = Instant::now();
        match self
            .clicks
            .release(now, self.mouse.into(), slop, link.as_ref(), shift)
        {
            links::Released::Open(target) => {
                match links::FileTarget::from_target(&target) {
                    Some(file) => self.file_pending = Some((file, now + FILE_OPEN_AFTER)),
                    None => self.links_out.push(target),
                }
                true
            }
            links::Released::Deliver(from) => {
                self.terminal_press(MouseButton::Left, from.into(), false);
                false
            }
            links::Released::Free => false,
        }
    }

    /// A press in the focused terminal, at a point in the window: it goes
    /// to the program if that asked for the mouse, and otherwise starts a
    /// selection. `twice` is for the second click of a double click whose
    /// first was kept back: that one goes first, press and release.
    fn terminal_press(&mut self, button: MouseButton, point: Vec2, twice: bool) {
        let mods = self.mods;
        let guard_on = self.options.config.billing_guard;
        let Some(local) = self.active_point(point, false) else {
            return;
        };
        let Some(slot) = self.active_slot_mut() else {
            return;
        };
        let press = MouseInput {
            action: MouseAction::Press,
            button: Some(button),
            mods,
            x: local.x,
            y: local.y,
        };
        // The program gets the mouse if it asked for it; Shift overrides
        // that so text can always be selected. So does typing being held
        // back from the session: the program is told of no click, and
        // text is selected as if it had not asked.
        let leave = if links::to_program(slot.session.wants_mouse(), mods.contains(Mods::SHIFT)) {
            slot.leave(guard_on, Sent::Typed)
        } else {
            None
        };
        if leave.is_some() {
            if twice {
                slot.session.mouse(press, leave);
                slot.session.mouse(
                    MouseInput {
                        action: MouseAction::Release,
                        ..press
                    },
                    leave,
                );
            }
            let sent = slot.session.mouse(press, leave);
            if sent && !self.mouse_held.contains(&button) {
                self.mouse_held.push(button);
            }
            self.mouse_captured = !self.mouse_held.is_empty();
        } else if button == MouseButton::Left {
            if twice {
                slot.session.select_press(local.x, local.y);
                slot.session.select_release(local.x, local.y);
            }
            slot.session.select_press(local.x, local.y);
            self.selecting = true;
        }
    }

    /// The pointer left the window.
    pub fn mouse_left(&mut self) {
        self.mouse_inside = false;
        self.hover = Hover::None;
        self.aim = Default::default();
        self.pointer_gone();
        self.launcher_dirty |= self.panel_hover(None);
    }

    fn part_of_heading(&self, hover: Hover) -> Option<(usize, Part)> {
        let (index, part) = match hover {
            Hover::Heading(index) => (index, 0),
            Hover::HeadingStar(index) => (index, 1),
            Hover::HeadingAdd(index) => (index, 2),
            _ => return None,
        };
        Some((index, (self.headings.get(index)?.key.clone(), part)))
    }

    /// The pointer is over this. It was brought there, unless it is as good as where it
    /// was, and the headings have gone elsewhere since.
    pub(super) fn take_aim(&mut self, hover: Hover, now: Instant) {
        let on = self.part_of_heading(hover).map(|(_, on)| on);
        let stirred = (self.aim.moved)
            .is_some_and(|at| now.saturating_duration_since(at) < STIRRED)
            && self.mouse.distance(self.aim.at) <= BROUGHT * self.scale;
        if stirred && on != self.aim.on {
            return;
        }
        if !stirred {
            self.aim.moved = None;
        }
        (self.aim.on, self.aim.at) = (on, self.mouse);
    }

    /// What is pointed at is about to be drawn so.
    pub(super) fn heading_shown(&mut self, now: Instant) {
        let key = self.part_of_heading(self.hover).map(|(_, (key, _))| key);
        let since = self
            .aim
            .shown
            .take()
            .filter(|(was, _)| Some(was) == key.as_ref());
        self.aim.shown = since.or(key.map(|key| (key, now)));
    }

    /// The button that was clicked a moment ago, if the pointer has rested on it since:
    /// wherever it has gone, a click is one on that. None if its heading is no more.
    fn clicked_again(&self, now: Instant) -> Option<Hover> {
        let ((key, part), at, when) = self.aim.clicked.as_ref()?;
        let lately = now.saturating_duration_since(*when) < AGAIN;
        if !lately || self.mouse.distance(*at) > BROUGHT * self.scale {
            return None;
        }
        let index = self
            .headings
            .iter()
            .position(|heading| heading.key == *key)?;
        Some(match part {
            1 => Hover::HeadingStar(index),
            _ => Hover::HeadingAdd(index),
        })
    }

    /// What the pointer is on, as it is lit and as a click takes it. And when that may be
    /// something else, if nothing moves.
    pub(super) fn under_the_pointer(&self, now: Instant) -> (Hover, Option<Instant>) {
        match self.clicked_again(now) {
            Some(again) => {
                let when = self.aim.clicked.as_ref().map(|(.., when)| *when + AGAIN);
                (again, when)
            }
            None => (self.hover_at(self.mouse), None),
        }
    }

    /// The user has the stack go by under the pointer. What comes there is what a click is
    /// on, once it has gone further than a finger slips between two clicks.
    fn scroll_by_hand(&mut self, by: f32, at_once: bool) {
        let was = self.scroll.offset;
        self.scroll_stack_to(was + by, at_once);
        self.aim.by_hand += self.scroll.offset - was;
        if self.aim.by_hand.abs() > BROUGHT * self.scale {
            (self.aim.clicked, self.aim.moved) = (None, None);
        }
    }

    /// What a click on something is a click on, where headings are about: the button that
    /// was clicked there a moment ago; nothing, if the pointer was not brought to what is
    /// there; and a heading's name, if its buttons had hardly been seen.
    pub(super) fn heading_clicked(&mut self, hover: Hover, now: Instant) -> Option<Hover> {
        if let Some(again) = self.clicked_again(now) {
            if let Some((.., when)) = &mut self.aim.clicked {
                *when = now;
            }
            self.aim.by_hand = 0.0;
            return Some(again);
        }
        self.aim.clicked = None;
        let since = |at: Instant| now.saturating_duration_since(at);
        self.take_aim(hover, now);
        let Some((index, on)) = self.part_of_heading(hover) else {
            return Some(hover);
        };
        if self.aim.on.as_ref() != Some(&on) {
            return None;
        }
        let shown = self.aim.shown.as_ref();
        let seen = shown.is_some_and(|(key, at)| *key == on.0 && since(*at) >= SEEN);
        if on.1 == 0 || self.is_half(index) && !seen {
            return Some(Hover::Heading(index));
        }
        self.aim.clicked = Some((on, self.mouse, now));
        self.aim.by_hand = 0.0;
        Some(hover)
    }

    /// A click on something in the stage rather than in the terminal.
    /// Returns false if the pointer is not over any such thing.
    fn click_stage(&mut self) -> bool {
        let now = Instant::now();
        let Some(hover) = self.heading_clicked(self.hover_at(self.mouse), now) else {
            return true;
        };
        // The stack rearranges after a close or a drag, sliding another
        // entry under the pointer; a double-click must not act on that too.
        let settling = self
            .last_swap
            .is_some_and(|at| now.duration_since(at) < SWAP_GUARD);
        match hover {
            // The usage readout is read, not pressed.
            Hover::None | Hover::Usage(_) => return false,
            Hover::Pane(id) => self.activate(id),
            Hover::NewButton => self.open_launcher(),
            Hover::Tag(PROMPTS_TAG) => self.open_prompts(),
            Hover::Tag(1) => self.toggle_split(),
            Hover::Tag(2) => self.open_machines(),
            Hover::Tag(3) => self.open_browser(None),
            Hover::Tag(SETTINGS_TAG) => self.open_settings(),
            Hover::Tag(OPTIONS_TAG) => self.open_session_options(),
            Hover::Tag(CHANGES_TAG) => self.open_changes(),
            Hover::Tag(ADJUTANT_TAG) => self.show_adjutant(),
            Hover::Tag(DICTATE_TAG) => {
                self.dictation_pressed(crate::popout::Win::Main);
            }
            // The update: fetch it, or stop waiting and restart.
            Hover::Tag(UPDATE_TAG) => {
                if let Some(updater) = &mut self.updater {
                    updater.click();
                }
            }
            Hover::Tag(_) => {}
            Hover::Heading(index) => {
                let project = self.headings.get(index).and_then(Heading::project);
                if let Some(project) = project.cloned() {
                    self.open_browser(Some(project));
                }
            }
            Hover::HeadingStar(index) => self.toggle_favorite(index),
            Hover::HeadingAdd(index) => match self.headings.get(index).map(|h| h.key.clone()) {
                Some(HeadingKey::Project(project)) => self.new_session_in(&project),
                Some(HeadingKey::Machine(machine)) => self.open_launcher_on(&machine),
                None => {}
            },
            Hover::Pet => {
                if let Some(view) = &mut self.pet {
                    view.life.click(now);
                }
            }
            Hover::PetBubble => {
                if let Some(view) = &mut self.pet {
                    view.life.dismiss();
                }
            }
            // A click on the bar is the bar's: nothing under it is
            // clicked, and nothing selected.
            Hover::Find(search::Part::Field) => {}
            Hover::Find(search::Part::Older) => self.find_step(true),
            Hover::Find(search::Part::Newer) => self.find_step(false),
            Hover::Find(search::Part::Close) => self.find_close(),
            // The button that lets typing through to a session billed per
            // token; a click beside it, on what holds the typing back, is
            // not one on what is under that. Either way a window that
            // did not have the keyboard takes it, as with any click there.
            Hover::GuardButton(id) => {
                self.accept_guard(id);
                if Some(id) != self.active {
                    self.activate(id);
                }
            }
            Hover::Guard(id) => {
                if Some(id) != self.active {
                    self.activate(id);
                }
            }
            Hover::Stack(_) | Hover::StackClose(_) | Hover::StackPop(_) if settling => {}
            // Pressed, not yet clicked: this may be the start of a drag to
            // another place in the stack. Letting go decides.
            Hover::EdgeMark(edge) => self.show_beyond(edge),
            // (On one of its buttons, it may be a click on that: see
            // `stack_released`.)
            Hover::Stack(id) | Hover::StackClose(id) | Hover::StackPop(id) => {
                self.stack_pressed(hover);
                let home = self.slot(id).map_or(self.mouse, |slot| {
                    let at = slot.motion.target();
                    Vec2::new(at.x, at.y)
                });
                self.drag = Some(StackDrag {
                    id,
                    from: self.mouse,
                    grab: self.mouse - home,
                    moved: false,
                });
                self.drag_order = self.stack.clone();
            }
        }
        self.hover = self.under_the_pointer(Instant::now()).0;
        true
    }

    pub fn mouse_button(&mut self, button: MouseButton, pressed: bool) {
        if pressed {
            self.user_acts();
            // (It is down anew: that it came up before went astray.)
            self.mouse_held.retain(|held| *held != button);
            self.mouse_captured = !self.mouse_held.is_empty();
        }
        // The sleigh flies over everything there is, and so does a press on
        // it while it has a present to give.
        if pressed && self.press_on_santa(button, Instant::now()) {
            // (A press still kept back had its release go astray.)
            self.clicks.cancel();
            return;
        }
        if !pressed && self.release_told(button) {
            self.armed_heard();
            return;
        }
        // A picture open over the window: a click beside it closes it,
        // and nothing under it is clicked.
        if self.viewer_button(crate::popout::Win::Main, button, pressed) {
            return;
        }
        self.armed_heard();
        // A press anywhere but on a close button that waits for its
        // second press puts that button back.
        if pressed {
            self.armed_pressed(button);
        }
        // A click on the pet is its own business (see `click_stage`).
        if pressed && (self.panel_open() || self.hover_at(self.mouse) != Hover::Pet) {
            self.pet_input();
        }
        // A press kept back on a link is let go: a click on the link, which
        // opens it and is nobody else's business, or not one after all.
        if button == MouseButton::Left && !pressed && self.clicks.holding() && self.release_link() {
            // (A click on a picture's path is the viewer's.)
            self.viewer_clicks(crate::popout::Win::Main);
            return;
        }
        if button == MouseButton::Left
            && !pressed
            && let Some(drag) = self.drop_dragged()
        {
            // Let go without having moved: a click, which shows the
            // session. Otherwise it was dropped where it now is.
            if !drag.moved && !self.panel_open() && !self.stack_released(drag.id) {
                self.activate(drag.id);
            }
            self.hover = if self.mouse_inside && !self.panel_open() {
                self.hover_at(self.mouse)
            } else {
                Hover::None
            };
            return;
        }
        // A double click on the title bar is one with a panel open too
        // (the first click of it closes the panel, where it can be closed).
        if pressed && button == MouseButton::Left && self.panel_open() {
            self.title_pressed();
        }
        if self.session_options.is_some() {
            if pressed && button == MouseButton::Left {
                self.session_options_click();
            }
            return;
        }
        if self.changes_button(button, pressed) {
            return;
        }
        if self.browser.is_some() {
            if pressed && button == MouseButton::Left {
                // The second click of a double click lands on a list that
                // has just changed under it: that is not a choice.
                let hasty = self
                    .browser_changed
                    .is_some_and(|at| at.elapsed() < SWAP_GUARD);
                // A click outside the panel dismisses it.
                let action = match self.launcher_cell(self.mouse) {
                    Some(_) if hasty => browser::Action::None,
                    Some((col, row)) => self
                        .browser
                        .as_mut()
                        .map_or(browser::Action::None, |p| p.click(col, row)),
                    None => browser::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_browser(action, None);
            }
            return;
        }
        if self.fleet.is_some() {
            if pressed && button == MouseButton::Left {
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .fleet
                        .as_mut()
                        .map_or(machines::Action::None, |p| p.click(col, row)),
                    None => machines::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_machines(action);
            }
            return;
        }
        if self.settings.is_some() {
            if pressed && button == MouseButton::Left {
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .settings
                        .as_mut()
                        .map_or(settings::Action::None, |p| p.click(col, row)),
                    None => settings::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_settings(action);
            }
            return;
        }
        if self.prompts.is_some() {
            if pressed && button == MouseButton::Left {
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .prompts
                        .as_mut()
                        .map_or(picker::Action::None, |p| p.click(col, row)),
                    None => picker::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_prompts(action);
            }
            return;
        }
        if self.launcher.is_some() {
            if pressed && button == MouseButton::Left {
                // A click outside the panel dismisses it.
                let action = match self.launcher_cell(self.mouse) {
                    Some((col, row)) => self
                        .launcher
                        .as_mut()
                        .map_or(launcher::Action::None, |l| l.click(col, row)),
                    None => launcher::Action::Close,
                };
                self.launcher_dirty = true;
                self.apply_launcher(action);
                self.ask_past();
            }
            return;
        }
        if pressed {
            if button == MouseButton::Left {
                // A press still kept back had its release go astray.
                self.clicks.cancel();
                if self.title_pressed() {
                    return;
                }
            }
            // A present takes a press on it, whichever button it is, and
            // nothing under it is pressed: no button, and no terminal.
            // So does a gift out of one, which the left button sends away.
            if self.press_on_gift(button) {
                return;
            }
            // And the card beside one had for the first time.
            if self.press_on_card(button) {
                return;
            }
            match self.press_on_present(button, Instant::now()) {
                PresentPress::Opens => {
                    self.open_present(None, None);
                    return;
                }
                PresentPress::Kept => return,
                PresentPress::Passes => {}
            }
            // Cupid and the balloon are behind whatever lies there.
            if self.press_on_a_caller(button, Instant::now()) {
                return;
            }
            if button == MouseButton::Left && self.click_stage() {
                return;
            }
            if button == MouseButton::Right && self.copy_link() {
                return;
            }
            let twice = match self.press_link(button) {
                links::Press::Held => return,
                links::Press::Twice => true,
                links::Press::Ordinary => false,
            };
            self.terminal_press(button, self.mouse, twice);
        } else if self.selecting && button == MouseButton::Left {
            self.selecting = false;
            if let Some(local) = self.active_point(self.mouse, true)
                && let Some(slot) = self.active_slot_mut()
            {
                slot.session.select_release(local.x, local.y);
            }
        }
    }

    /// A button came up that went down in the focused terminal, whose program was told
    /// so: it is told of this too, whatever has opened over the window since.
    fn release_told(&mut self, button: MouseButton) -> bool {
        let Some(at) = self.mouse_held.iter().position(|held| *held == button) else {
            return false;
        };
        self.mouse_held.remove(at);
        self.mouse_captured = !self.mouse_held.is_empty();
        let mods = self.mods;
        let guard_on = self.options.config.billing_guard;
        if let Some(local) = self.active_point(self.mouse, true)
            && let Some(slot) = self.active_slot_mut()
        {
            let leave = slot.leave(guard_on, Sent::Passing);
            let release = MouseInput {
                action: MouseAction::Release,
                button: Some(button),
                mods,
                x: local.x,
                y: local.y,
            };
            slot.session.mouse(release, leave);
        }
        true
    }

    /// Whether the title bar has been double-clicked since last asked.
    pub fn take_title_double_click(&mut self) -> bool {
        std::mem::take(&mut self.title_double_click)
    }

    /// A press of the left button: whether it is on an empty part of the
    /// title bar, and the second of a double click there. (The system
    /// moves the window by its title bar by itself, but the presses come
    /// here, so a double click is not seen by the system's own handling.)
    fn title_pressed(&mut self) -> bool {
        let at = self.mouse;
        // With a panel open, whatever of the title bar is clear of it.
        // (A present on a window's edge may reach up into the bar, and so
        // may a gift: a press on one is its own.)
        let empty = if self.panel_open() {
            self.launcher_cell(at).is_none()
        } else if self.press_on_present(MouseButton::Left, Instant::now()) != PresentPress::Passes
            || self.over_gift()
        {
            false
        } else {
            matches!(self.hover_at(at), Hover::None | Hover::Usage(_))
        };
        if !(empty && self.mouse_inside && (0.0..self.top_inset).contains(&at.y)) {
            self.title_press = None;
            return false;
        }
        let now = Instant::now();
        let second = self.title_press.take().is_some_and(|(then, was)| {
            now.duration_since(then) < DOUBLE_CLICK
                && was.distance(at) <= DOUBLE_CLICK_REACH * self.scale
        });
        if second {
            self.title_double_click = true;
        } else {
            self.title_press = Some((now, at));
        }
        second
    }

    /// Whether the pointer is over the column the stack is in.
    pub(super) fn over_stack(&self) -> bool {
        self.mouse_inside && self.mouse.x < self.layout.stack_w
    }

    /// A mouse wheel turned by so many notches; positive moves towards
    /// the bottom. Over the stack each notch is a step the stack slides
    /// by; anywhere else it is three lines of the terminal.
    pub fn wheel(&mut self, notches: f32) {
        if self.viewer_over(crate::popout::Win::Main) {
            let lines = 3.0 * self.term.cell_metrics().height as f32;
            self.viewer_scroll(crate::popout::Win::Main, notches * lines);
            return;
        }
        if !self.panel_open() && self.over_stack() {
            self.scroll_by_hand(notches * WHEEL_STEP * self.scale, false);
            return;
        }
        self.scroll(notches * 3.0 * self.line_height());
    }

    /// Scroll by a distance in physical pixels; positive moves towards the
    /// bottom of the terminal, or of the stack if the pointer is over
    /// that.
    pub fn scroll(&mut self, pixels: f32) {
        if self.viewer_over(crate::popout::Win::Main) {
            self.viewer_scroll(crate::popout::Win::Main, pixels);
            return;
        }
        self.pet_input();
        if self.session_options.is_some() {
            // Nothing in it scrolls, and nothing under it is to.
            return;
        }
        if self.changes_scroll(pixels) {
            return;
        }
        if let Some(panel) = &mut self.browser {
            // The list of conversations scrolls, a row at a time.
            self.scroll_accum += pixels;
            let rows = (self.scroll_accum / self.layout.grid.cell_h as f32).trunc();
            self.scroll_accum -= rows * self.layout.grid.cell_h as f32;
            if rows != 0.0 && panel.scroll(rows as i32) {
                self.launcher_dirty = true;
                // Another row is under the pointer now.
                let at = self.launcher_cell(self.mouse);
                self.panel_hover(at);
            }
            return;
        }
        if let Some(panel) = &mut self.settings {
            // The list of themes scrolls, a row at a time, when it is open.
            self.scroll_accum += pixels;
            let rows = (self.scroll_accum / self.layout.grid.cell_h as f32).trunc();
            self.scroll_accum -= rows * self.layout.grid.cell_h as f32;
            if rows != 0.0 && panel.scroll(rows as i32) {
                self.launcher_dirty = true;
                let at = self.launcher_cell(self.mouse);
                self.panel_hover(at);
            }
            return;
        }
        if let Some(panel) = &mut self.launcher {
            // The past conversations listed in it scroll, a row at a time.
            self.scroll_accum += pixels;
            let rows = (self.scroll_accum / self.layout.grid.cell_h as f32).trunc();
            self.scroll_accum -= rows * self.layout.grid.cell_h as f32;
            if rows != 0.0 && panel.scroll(rows as i32) {
                self.launcher_dirty = true;
                let at = self.launcher_cell(self.mouse);
                self.panel_hover(at);
            }
            return;
        }
        if self.panel_open() {
            return;
        }
        // Over the stack, the stack scrolls, with the fingers; a terminal
        // never does.
        if self.over_stack() {
            self.scroll_by_hand(pixels, true);
            return;
        }
        let mods = self.mods;
        let cell_h = self.layout.grid.cell_h as f32;
        let Some(local) = self.active_point(self.mouse, false) else {
            return;
        };
        self.scroll_accum += pixels;
        let lines = (self.scroll_accum / cell_h).trunc();
        if lines == 0.0 {
            return;
        }
        self.scroll_accum -= lines * cell_h;
        let guard_on = self.options.config.billing_guard;
        if let Some(slot) = self.active_slot_mut() {
            // (Held back from the program, the wheel still scrolls what
            // the terminal itself keeps.)
            let leave = slot.leave(guard_on, Sent::Passing);
            slot.session
                .scroll(lines as i32, local.x, local.y, mods, leave);
        }
    }
}
