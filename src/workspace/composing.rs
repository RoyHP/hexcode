//! What an input method is composing (a long press's accent, Japanese
//! or Chinese before it is chosen, dictation's words while it listens, if
//! it shows them that way), as the windows keep it: shown at the cursor
//! of the session that has the keyboard in the window it is composed in,
//! underlined, and never sent (see `crate::compose`); and where the
//! system's own windows for typing go, by that cursor.
//!
//! It is shown in sessions only. A panel (the new-session panel, the
//! settings, the prompt picker…) or a find bar that has the keyboard
//! takes what is committed as ever, but shows nothing while it is
//! composed.
//!
//! It goes when it is committed or the input method lets it go, when
//! its window loses the keyboard, and when what has the keyboard there
//! changes (another session is focused, a panel or the find bar opens, a
//! picture is opened over the window, the session goes): it is not shown somewhere else from then on,
//! though the input method may still have it, and shows it again with
//! its next word.

use super::*;
use crate::popout::Win;

/// What an input method is composing in one of the app's windows.
pub(super) struct Composition {
    win: Win,
    text: String,
    /// Where the input method's caret is in it, in bytes, if it said.
    caret: Option<usize>,
    /// The session it is shown in: the one the keyboard was with in the
    /// window when it came, or none (a panel had it, say).
    shown: Option<SessionId>,
}

impl Workspace {
    /// The session that what is typed in a window goes to: none where it
    /// goes to a panel, a find bar or a picture open over the window, or
    /// the window does not have the keyboard.
    pub(super) fn typing_target(&self, win: Win) -> Option<SessionId> {
        // (An open picture has the keys, and lets nothing be typed.)
        if self.viewer_over(win) {
            return None;
        }
        let id = match win {
            Win::Main => {
                if !self.window_focused || self.panel_open() || self.find.is_some() {
                    return None;
                }
                self.active.filter(|id| !self.pops.has(*id))?
            }
            Win::Pop(id) => {
                if !self.pops.takes_typing(id) {
                    return None;
                }
                id
            }
            // (What is typed there goes to no session.)
            Win::Adjutant => return None,
        };
        self.slot(id).filter(|slot| !slot.exited).map(|_| id)
    }

    /// Whether something is being composed, and shown, in a window.
    pub fn composing_in(&self, win: Win) -> bool {
        if win == Win::Adjutant {
            return self.adjutant_composing();
        }
        self.composition
            .as_ref()
            .is_some_and(|c| c.win == win && c.shown.is_some())
    }

    /// What an input method is composing in a window: `text`, with its
    /// caret `caret` bytes in. Empty, nothing is being composed there.
    pub fn compose_in(&mut self, win: Win, text: &str, caret: Option<usize>) {
        if !text.is_empty() {
            self.user_acts();
        }
        if win == Win::Adjutant {
            return self.adjutant_compose(text, caret);
        }
        // (Under an open picture nothing is composed at all, not even to
        // be shown nowhere.)
        if text.is_empty() || self.viewer_over(win) {
            self.end_composing(win);
            return;
        }
        // (Typing, though no key of it comes to the session yet.)
        self.last_key = Some(Instant::now());
        let shown = self.typing_target(win);
        self.composition = Some(Composition {
            win,
            text: text.to_owned(),
            caret,
            shown,
        });
        self.tend_composing();
    }

    /// Nothing is being composed in a window any more: it was committed,
    /// let go, or the window lost the keyboard.
    pub(super) fn end_composing(&mut self, win: Win) {
        if self.composition.as_ref().is_some_and(|c| c.win == win) {
            self.composition = None;
            self.tend_composing();
        }
    }

    /// Show what is composed in the session it is for, and in no other.
    /// Asked whenever a window is drawn, and whenever what is composed
    /// changes: it costs a few comparisons when nothing has.
    pub(super) fn tend_composing(&mut self) {
        // What has the keyboard there is not what had it: it goes.
        if let Some(c) = &self.composition
            && self.typing_target(c.win) != c.shown
        {
            self.composition = None;
        }
        let shown = self.composition.as_ref().and_then(|c| c.shown);
        if self.composing_shown != shown
            && let Some(old) = self.composing_shown
            && let Some(slot) = self.slot_mut(old)
        {
            slot.session.set_composing(None, None);
            self.pops.touch(old);
        }
        self.composing_shown = shown;
        if let Some(c) = &self.composition
            && let Some(id) = c.shown
            && let Some(slot) = self.slots.iter_mut().find(|slot| slot.session.id == id)
        {
            let changed = slot.session.composing() != Some(c.text.as_str());
            slot.session.set_composing(Some(&c.text), c.caret);
            if changed {
                self.pops.touch(id);
            }
        }
    }

    /// Where the system's windows for typing go in a window (an input
    /// method's candidates, dictation's microphone): the cell of the
    /// cursor of the session that has the keyboard there, or where what
    /// is composed begins, as its left, top, width and height in the
    /// window's pixels. None where no session has the keyboard there.
    pub fn ime_spot_in(&self, win: Win) -> Option<[f32; 4]> {
        if win == Win::Adjutant {
            return self.adjutant_caret();
        }
        let id = self.typing_target(win)?;
        let slot = self.slot(id)?;
        let (x, y) = slot.session.ime_cell()?;
        let corner = match win {
            Win::Main => {
                // (As the pointer is placed on it: see `active_point`.)
                self.shown_pose(slot)?;
                let size = Vec2::new(self.layout.tile.0, self.layout.tile.1);
                let (cx, cy) = self.layout.centers[usize::from(self.split && self.focus_right)];
                Vec2::new(cx, cy) - size / 2.0
            }
            Win::Pop(_) => self.pops.term_corner(id)?,
            Win::Adjutant => return None,
        };
        let grid = slot.session.grid();
        let (w, h) = (grid.cell_w as f32, grid.cell_h as f32);
        Some([
            corner.x + grid.pad as f32 + f32::from(x) * w,
            corner.y + (grid.pad + grid.top) as f32 + f32::from(y) * h,
            w,
            h,
        ])
    }

    /// What `dump` says of it: what is composed and where it is shown,
    /// and where the system's windows would go in each window, in points.
    pub fn describe_composing(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(c) = &self.composition {
            let shown = c
                .shown
                .map_or("nowhere".to_owned(), |id| format!("session {id}"));
            lines.push(format!("composing: {:?} shown in {shown}", c.text));
        }
        let wins = std::iter::once(Win::Main).chain(self.popouts().into_iter().map(Win::Pop));
        for win in wins {
            let Some([x, y, w, h]) = self.ime_spot_in(win) else {
                continue;
            };
            let scale = match win {
                Win::Main => self.scale,
                Win::Pop(id) => self.pops.scale_of(id).unwrap_or(self.scale),
                Win::Adjutant => self.scale,
            };
            let at = |v: f32| (v / scale).round();
            let place = match win {
                Win::Main => "the main window".to_owned(),
                Win::Pop(id) => format!("session {id}'s own window"),
                Win::Adjutant => "Adjutant's window".to_owned(),
            };
            lines.push(format!(
                "typing spot: {},{} {}x{} in {place}",
                at(x),
                at(y),
                at(w),
                at(h)
            ));
        }
        lines
    }
}
