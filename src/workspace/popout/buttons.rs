//! The buttons on a session's preview in the stack: the one that closes
//! the session and the one that takes it out into a window of its own
//! (or, if it is out, brings it back).
//!
//! They show on the preview the pointer is over, where and as large as
//! `popout::preview_buttons` says, and take a press only once that
//! preview has been drawn with the pointer on it (see
//! `popout::button_takes`). A press on either does nothing by itself: it
//! is a click when the button is let go on the same button, so a press
//! that slides from one to the other, or off, is nobody's; and one that
//! goes far enough is a drag of the preview, as from anywhere on it.
//!
//! Ending a session cannot be taken back, so the close button asks twice
//! (`popout::Armed`): the first click arms it, and it says so; the second
//! ends the session. Whatever else happens puts it back.
//!
//! A session at full size has no button of its own: it is closed from its
//! preview, or by the key.

use super::*;
use crate::popout::Pressed;

/// What an armed close button is written on, and its own colour. Red is
/// the armed button's alone: one that is only pointed at is lit, like the
/// button under it, and no more.
const ARMED_FACE: [u8; 3] = [0xe2, 0x3f, 0x3a];
const ARMED_FILL: [f32; 4] = [0.92, 0.26, 0.24, 1.0];
const POINTED_FILL: [f32; 4] = [0.42, 0.45, 0.52, 1.0];
const PLAIN_FILL: [f32; 4] = [0.20, 0.22, 0.27, 0.96];

/// What is kept between an armed close button and its words, in points.
const ARMED_GAP: f32 = 3.0;

/// The question itself, as it is put on a preview too narrow for more.
const ARMED_ASKS: &str = "close?";

/// A preview's buttons where they are in the window.
struct Placed {
    radius: f32,
    close: Option<Vec2>,
    pop: Option<Vec2>,
    /// Whether one is under the other.
    stacked: bool,
    /// The preview's left edge, and its right.
    left: f32,
    right: f32,
}

impl Workspace {
    /// The session whose preview the pointer is over, or on a button of.
    fn pointed_preview(&self) -> Option<SessionId> {
        match self.hover {
            Hover::Stack(id) | Hover::StackClose(id) | Hover::StackPop(id) => Some(id),
            _ => None,
        }
    }

    /// The buttons of a session's preview, drawn at `pose`.
    fn placed_buttons(&self, slot: &Slot, pose: Pose) -> Placed {
        let quad = Scene::corners(self.viewport, &self.tile_params(slot, pose, false));
        let size = (quad[1].x - quad[0].x, quad[2].y - quad[1].y);
        let buttons = popout::preview_buttons(size, self.scale);
        // (Measured from the corner they are in.)
        let origin = Vec2::new(quad[1].x - size.0, quad[1].y);
        let at = |middle: (f32, f32)| origin + Vec2::from(middle);
        Placed {
            radius: buttons.radius,
            close: buttons.close.map(at),
            pop: buttons.pop.map(at),
            stacked: buttons.pop.is_some() && !buttons.beside(),
            left: origin.x,
            right: quad[1].x,
        }
    }

    /// Which button of the preview under the pointer a point is on. Only
    /// the stack entry under the pointer shows its buttons, so only that
    /// one's can be pressed; and only once it has been drawn so: a press
    /// that comes with the pointer is one on the preview.
    pub(in crate::workspace) fn button_at(&self, point: Vec2, in_stack: bool) -> Option<Hover> {
        let id = self
            .pointed_preview()
            .filter(|id| self.pops.seen.get() == Some(*id))?;
        let slot = self
            .slot(id)
            .filter(|_| in_stack && self.stack.contains(&id))?;
        let placed = self.placed_buttons(slot, slot.motion.target());
        let on = |at: Option<Vec2>| {
            at.is_some_and(|at| popout::button_takes(true, point.into(), at.into(), placed.radius))
        };
        if on(placed.close) {
            Some(Hover::StackClose(id))
        } else if on(placed.pop) {
            Some(Hover::StackPop(id))
        } else {
            None
        }
    }

    /// The buttons of the preview under the pointer, to be drawn over it;
    /// with what an armed close button says.
    pub(in crate::workspace) fn button_tiles(&self) -> Vec<(&TileGpu, TileParams)> {
        let mut tiles = Vec::new();
        let Some(slot) = self.pointed_preview().and_then(|id| self.slot(id)) else {
            return tiles;
        };
        let id = slot.session.id;
        self.pops.seen.set(Some(id));
        let placed = self.placed_buttons(slot, slot.motion.pose());
        let button = |at: Vec2, icon: Icon, fill: [f32; 4]| TileParams {
            radius: placed.radius,
            border_color: [1.0, 1.0, 1.0, 0.28],
            border_width: self.scale.max(1.0),
            glow_radius: 8.0 * self.scale,
            shadow: 0.8,
            icon,
            fill,
            ..TileParams::plain(at.extend(0.0), Vec2::splat(placed.radius * 2.0))
        };
        if let Some(at) = placed.close {
            let armed = self.pops.armed.which() == Some(id);
            let fill = match (armed, self.hover == Hover::StackClose(id)) {
                (true, _) => ARMED_FILL,
                (false, true) => POINTED_FILL,
                (false, false) => PLAIN_FILL,
            };
            let params = button(at, Icon::Cross, fill);
            // Pressed once, it says that it waits for the second press.
            tiles.push((
                &slot.close,
                if armed {
                    TileParams {
                        border_color: [1.0, 1.0, 1.0, 0.92],
                        border_width: (1.5 * self.scale).max(1.0),
                        ..params
                    }
                } else {
                    params
                },
            ));
            if armed && let Some((note, words)) = self.armed_note_params() {
                tiles.push((&note.tile, words));
            }
        }
        if let Some(at) = placed.pop {
            let fill = if self.hover == Hover::StackPop(id) {
                [0.24, 0.42, 0.78, 1.0]
            } else {
                PLAIN_FILL
            };
            tiles.push((self.pops.button(), button(at, Icon::PopOut, fill)));
        }
        tiles
    }

    /// The left button went down on a preview, or on one of its buttons.
    /// Nothing comes of it until it is let go (`stack_released`).
    pub(in crate::workspace) fn stack_pressed(&mut self, on: Hover) {
        match on {
            Hover::StackClose(_) | Hover::StackPop(_) => self.pops.pressed = Some(on),
            Hover::Stack(id) => {
                let seen = self.pops.seen.get() == Some(id);
                self.pops.cold = popout::click_waits(self.pops.has(id), seen).then_some(id);
            }
            _ => {}
        }
    }

    /// A mouse button went down in the main window: anywhere but on the
    /// armed close button, that one is put back.
    pub(in crate::workspace) fn armed_pressed(&mut self, button: MouseButton) {
        // (A press whose release never came, the window having lost the
        // pointer meanwhile, is forgotten: this is another press.)
        self.pops.pressed = None;
        self.pops.cold = None;
        if self.pops.armed.which().is_none() {
            return;
        }
        let on = match self.hover_at(self.mouse) {
            Hover::StackClose(id) if button == MouseButton::Left && !self.panel_open() => Some(id),
            _ => None,
        };
        self.pops.armed.pressed_on(on);
    }

    /// A mouse button went down or came up in the main window: over the
    /// stack (on a preview, sliding or not, or between two), while it is
    /// too soon after a close for a close button to be armed, it is too
    /// soon again (see `popout::SETTLES`).
    pub(in crate::workspace) fn armed_heard(&mut self) {
        let over = self.mouse.x < self.layout.stack_w
            || matches!(
                self.hover_at(self.mouse),
                Hover::Stack(_) | Hover::StackClose(_) | Hover::StackPop(_)
            );
        if over {
            self.pops.armed.heard(Instant::now());
        }
    }

    /// Whether every preview in the stack is where it is going: none is
    /// sliding into another's place.
    fn stack_still(&self) -> bool {
        (self.stack.iter())
            .filter_map(|id| self.slot(*id))
            .all(|slot| slot.motion.placed())
    }

    /// The armed close button is put back: a key was pressed, something
    /// typed or dropped on the window, the window lost the keyboard, the
    /// pointer left it. A press
    /// held on one of a preview's buttons through that is no click either.
    pub(in crate::workspace) fn disarm(&mut self) {
        self.pops.armed.disarm();
        self.pops.pressed = None;
    }

    /// The pointer is on nothing in the main window any more: it left, or
    /// the keyboard went to a session's own window and nothing is heard
    /// here of where the pointer moves. No preview is under it, whatever
    /// the last picture showed: a click that comes back with it finds no
    /// button, and the armed one is put back.
    pub(in crate::workspace) fn pointer_gone(&mut self) {
        self.pops.seen.set(None);
        self.disarm();
    }

    /// The left button was let go on the preview of session `id` without
    /// having dragged it. Returns whether that was something other than a
    /// click on the preview, which shows its session: a click on one of
    /// its buttons, if the press began on that button and is let go on
    /// it (and nothing at all, if it is let go elsewhere); or the first
    /// click on the preview of a session that is out, which only brings
    /// the keyboard here (see `popout::click_waits`).
    pub(in crate::workspace) fn stack_released(&mut self, id: SessionId) -> bool {
        if self.pops.cold.take() == Some(id) {
            return true;
        }
        let Some(on) = self.pops.pressed.take() else {
            return false;
        };
        if self.hover_at(self.mouse) != on {
            return true;
        }
        match on {
            // Out into a window of its own; or, from one, back to its
            // place here, as quietly as when its window is closed while
            // the keyboard is elsewhere.
            Hover::StackPop(id) => {
                if self.pops.has(id) {
                    self.pop_in(id);
                } else {
                    self.ask_pop_out(id);
                }
            }
            Hover::StackClose(id) => {
                let Some(center) = self.close_button_center(id) else {
                    return true;
                };
                // (Counted from now, when it is let go: see the rule.)
                let now = Instant::now();
                let still = self.stack_still();
                if self.pops.armed.press(id, now, center.into(), still) == Pressed::Ends {
                    self.last_swap = Some(Instant::now());
                    self.remove(id);
                }
            }
            _ => {}
        }
        true
    }

    /// Where a session's close button is drawn now, if it has one.
    fn close_button_center(&self, id: SessionId) -> Option<Vec2> {
        let slot = self.slot(id)?;
        self.placed_buttons(slot, slot.motion.pose()).close
    }

    /// The main window is being drawn: the armed close button stays
    /// armed only if it is the one in this picture (the pointer is on its
    /// preview still, though it need not be on the button), where it was
    /// (see `popout::Armed::tend`). Returns when the window is to be
    /// drawn again for it.
    pub(in crate::workspace) fn armed_tend(&mut self, now: Instant) -> Option<Instant> {
        self.pops.armed.which()?;
        let shown = self
            .pointed_preview()
            .filter(|_| !self.panel_open())
            .and_then(|id| {
                self.close_button_center(id)
                    .map(|at| (id, <(f32, f32)>::from(at)))
            });
        self.pops.armed.tend(now, shown);
        self.pops.armed.until()
    }

    /// What the armed close button says beside itself, drawn if it is not
    /// yet.
    pub(in crate::workspace) fn draw_armed(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(id) = self.pops.armed.which() else {
            self.pops.armed_note = None;
            return;
        };
        let words = self.armed_words(id);
        if words.is_empty() {
            self.pops.armed_note = None;
            return;
        }
        let glyphs = self.term.atlas_generation();
        if self
            .pops
            .armed_note
            .as_ref()
            .is_some_and(|(label, of)| *of == glyphs && label.text == words.to_owned())
        {
            return;
        }
        let label = chip_label(
            &mut self.term,
            &self.gpu,
            &self.scene,
            encoder,
            words,
            [0xff, 0xff, 0xff],
            Some(ARMED_FACE),
        );
        self.pops.armed_note = Some((label, glyphs));
    }

    /// What an armed close button says and where: the words, and the
    /// middle of their right end.
    ///
    /// They go to the left of the button, on its line, where the other
    /// button is under it; and otherwise under the buttons, their end at
    /// the close button's. On a preview too narrow for the question there
    /// they go under its buttons and over its middle, out past its sides
    /// as far as the stack's column lets them (`popout::note_left`): a
    /// narrow preview is where a press lands on the button unmeant, and
    /// is not to be the one where the button does not say what it waits
    /// for. Failing even that, as much as fits in the usual place.
    fn armed_note(&self, id: SessionId) -> Option<(&'static str, Vec2)> {
        let slot = self.slot(id)?;
        let placed = self.placed_buttons(slot, slot.motion.pose());
        let close = placed.close?;
        let r = placed.radius;
        let gap = ARMED_GAP * self.scale;
        let cell = self.term.cell_metrics();
        let label = self.layout.label_scale;
        let (wide, line) = (cell.width as f32 * label, cell.height as f32 * label);
        let cols = |room: f32| (room / wide.max(1.0)).max(0.0) as usize;
        // Under whatever buttons there are.
        let low = placed.pop.map_or(close.y, |pop| pop.y.max(close.y));
        let under = low + r + (gap / 2.0).round() + line / 2.0;
        let (end, room) = if placed.stacked {
            let right = close.x - r - gap;
            (Vec2::new(right, close.y), right - placed.left - gap)
        } else {
            let right = close.x + r;
            (Vec2::new(right, under), right - placed.left - gap)
        };
        let usual = popout::armed_words(cols(room));
        let l = &self.layout;
        let column = (l.preview_left, l.preview_left + l.preview_w);
        if usual.len() < ARMED_ASKS.len() && cols(column.1 - column.0) >= ARMED_ASKS.len() {
            let width = ARMED_ASKS.len() as f32 * wide;
            let left = popout::note_left((placed.left, placed.right), column, width);
            return Some((ARMED_ASKS, Vec2::new(left + width, under)));
        }
        Some((usual, end))
    }

    /// The words for an armed close button (see `armed_note`).
    fn armed_words(&self, id: SessionId) -> &'static str {
        self.armed_note(id).map_or("", |(words, _)| words)
    }

    /// Where those words are drawn.
    fn armed_note_params(&self) -> Option<(&Label, TileParams)> {
        let id = self.pops.armed.which()?;
        let (label, _) = self.pops.armed_note.as_ref()?;
        let (_, end) = self.armed_note(id)?;
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * self.layout.label_scale;
        let center = Vec2::new(end.x - size.x / 2.0, end.y);
        Some((
            label,
            TileParams {
                radius: 4.0 * self.scale,
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    /// The armed close button, for diagnostics: whose it is, what it
    /// says, and how long it still waits.
    pub(in crate::workspace) fn describe_armed(&self) -> Option<String> {
        let id = self.pops.armed.which()?;
        let left = self.pops.armed.until().map_or(0, |until| {
            until.saturating_duration_since(Instant::now()).as_millis()
        });
        let at = self.close_button_center(id).unwrap_or_default() / self.scale;
        Some(format!(
            "close button armed: session {id} at={:.0},{:.0} says {:?} waits {left} ms more",
            at.x,
            at.y,
            self.armed_words(id).trim(),
        ))
    }

    /// The buttons of the preview under the pointer, for diagnostics:
    /// the preview's size, each button's middle and how large they are,
    /// in points, and whether the preview has been drawn so.
    pub(in crate::workspace) fn describe_preview_buttons(&self) -> Option<String> {
        let id = self.pointed_preview()?;
        let slot = self.slot(id)?;
        let pose = slot.motion.pose();
        let quad = Scene::corners(self.viewport, &self.tile_params(slot, pose, false));
        let size = Vec2::new(quad[1].x - quad[0].x, quad[2].y - quad[1].y) / self.scale;
        let placed = self.placed_buttons(slot, pose);
        // (What they take of the preview, from its top-left corner: what
        // anything else put on a preview keeps clear of.)
        let taken = popout::preview_buttons((size * self.scale).into(), self.scale)
            .bounds()
            .map_or("none".to_owned(), |(x, y, w, h)| {
                let s = self.scale;
                format!("{:.0},{:.0} {:.0}x{:.0}", x / s, y / s, w / s, h / s)
            });
        let at = |middle: Option<Vec2>| match middle {
            Some(middle) => {
                let middle = middle / self.scale;
                format!("{:.0},{:.0}", middle.x, middle.y)
            }
            None => "none".to_owned(),
        };
        Some(format!(
            "preview buttons: session {id} preview={:.0}x{:.0} close={} pop={} radius={:.1} ({}) take={taken} seen={}",
            size.x,
            size.y,
            at(placed.close),
            at(placed.pop),
            placed.radius / self.scale,
            match (placed.pop, placed.stacked) {
                (None, _) => "alone",
                (Some(_), true) => "under",
                (Some(_), false) => "beside",
            },
            self.pops.seen.get() == Some(id),
        ))
    }
}
