//! Scrolling sideways. Two fingers on a trackpad move both ways at once, and
//! never quite straight: a scroll is taken for one way or the other as it
//! begins, and is that for as long as it lasts, so that what is read does not
//! slide aside while somebody goes down it. A wheel turned with Shift held, or
//! one that tilts, says which way it goes itself.
//!
//! What is under a panel does not scroll, and nothing the app itself shows
//! goes sideways: only a program in a terminal does, one that follows the
//! mouse. (Claude Code does so with a table or some code wider than its
//! window.) It is told as every terminal tells it, by the wheel's buttons for
//! left and right.

use std::time::{Duration, Instant};

use glam::Vec2;

use super::*;
use crate::popout::Win;

/// How long no more has come of a scroll when the next one is another.
const ANOTHER: Duration = Duration::from_millis(150);
/// How far it has gone, in points, when it is told which way it is going; and
/// how much further to the side than up or down it has to have gone by then.
const TOLD: f32 = 3.0;
const ASIDE: f32 = 1.5;

/// A scroll on a trackpad: which way it goes, once that is told.
#[derive(Debug, Default)]
pub(super) struct Way {
    last: Option<Instant>,
    gone: Vec2,
    /// How far it went to the side before it was told.
    held: f32,
    aside: Option<bool>,
}

impl Way {
    /// So far more has it gone (`begins`: a new one, as the system has it).
    /// What of that is for what is scrolled. Until it is told which way it
    /// goes, up and down goes on as it comes.
    fn goes(&mut self, by: Vec2, begins: bool, scale: f32, now: Instant) -> Vec2 {
        let over = |last| now.saturating_duration_since(last) > ANOTHER;
        if begins || self.last.is_none_or(over) {
            *self = Self::default();
        }
        self.last = Some(now);
        if self.aside.is_none() {
            self.gone += by.abs();
            self.held += by.x;
            if self.gone.max_element() >= TOLD * scale {
                self.aside = Some(self.gone.x > ASIDE * self.gone.y);
                if self.aside == Some(true) {
                    return Vec2::new(self.held, 0.0);
                }
            }
            return Vec2::new(0.0, by.y);
        }
        match self.aside {
            Some(true) => Vec2::new(by.x, 0.0),
            _ => Vec2::new(0.0, by.y),
        }
    }
}

impl Workspace {
    /// Two fingers moved over a window by so far, in physical pixels: positive
    /// is towards the right and the bottom of what is scrolled.
    pub fn fingers_in(&mut self, win: Win, by: Vec2, begins: bool, now: Instant) {
        let by = self.way.goes(by, begins, self.scale, now);
        if by.y != 0.0 {
            self.scroll_in(win, by.y);
        }
        if by.x != 0.0 {
            self.aside_in(win, by.x);
        }
    }

    /// A wheel was turned by so many notches over a window, either way.
    pub fn notches_in(&mut self, win: Win, by: Vec2) {
        if by.y != 0.0 {
            self.wheel_in(win, by.y);
        }
        if by.x != 0.0 {
            let line = self.step_aside(win);
            self.aside_in(win, by.x * 3.0 * line);
        }
    }

    /// How far a program is scrolled sideways for one step, in physical
    /// pixels: as far as it is for a line up or down.
    fn step_aside(&self, win: Win) -> f32 {
        match win {
            Win::Main => self.layout.grid.cell_h as f32,
            Win::Pop(id) => self.pop_line(id),
        }
    }

    /// Scroll what is under the pointer sideways by a distance in physical
    /// pixels, if that is a program that can be.
    pub fn aside_in(&mut self, win: Win, pixels: f32) {
        self.pops.news();
        if self.viewer_over(win) {
            return;
        }
        let line = self.step_aside(win).max(1.0);
        let guard_on = self.options.config.billing_guard;
        match win {
            Win::Main => {
                if self.panel_open() || self.over_stack() {
                    return;
                }
                let Some(at) = self.active_point(self.mouse, false) else {
                    return;
                };
                let steps = whole(&mut self.aside_accum, pixels, line);
                let mods = self.mods;
                if let Some(slot) = self.active_slot_mut() {
                    let leave = slot.leave(guard_on, Sent::Passing);
                    slot.session.scroll_aside(steps, at.x, at.y, mods, leave);
                }
            }
            Win::Pop(id) => self.pop_aside(id, pixels, line),
        }
    }
}

/// How many whole steps have come together, and what is left for the next.
pub(super) fn whole(left: &mut f32, pixels: f32, step: f32) -> i32 {
    *left += pixels;
    let steps = (*left / step).trunc();
    *left -= steps * step;
    steps as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(way: &mut Way, moves: &[(f32, f32)], from: Instant) -> Vec2 {
        let mut now = from;
        moves
            .iter()
            .map(|(x, y)| {
                now += Duration::from_millis(8);
                way.goes(Vec2::new(*x, *y), false, 2.0, now)
            })
            .sum()
    }

    #[test]
    fn a_scroll_goes_one_way_for_as_long_as_it_lasts() {
        let now = Instant::now();
        // Down, not quite straight, and at its end more to the side than down:
        // nothing goes aside, and nothing of the way down is lost.
        let mut way = Way::default();
        let down = [(1.0, 3.0), (2.0, 8.0), (-3.0, 12.0), (5.0, 9.0), (4.0, 1.0)];
        assert_eq!(all(&mut way, &down, now), Vec2::new(0.0, 33.0));
        // To the side, not quite straight: nothing of the way aside is lost.
        let mut way = Way::default();
        let aside = [(2.0, 0.0), (3.0, 1.0), (9.0, -1.0), (8.0, 4.0), (1.0, 3.0)];
        let gone = all(&mut way, &aside, now);
        assert_eq!(gone.x, 23.0);
        assert!(gone.y.abs() <= 1.0, "{gone}");
        // Between the two it is down.
        let mut way = Way::default();
        assert_eq!(all(&mut way, &[(6.0, 5.0), (6.0, 5.0)], now).x, 0.0);
    }

    #[test]
    fn the_next_scroll_may_go_the_other_way() {
        let now = Instant::now();
        let mut way = Way::default();
        assert_eq!(all(&mut way, &[(0.0, 20.0)], now).x, 0.0);
        // After a pause; and at once, if the system says that it begins.
        let later = now + Duration::from_millis(400);
        assert_eq!(all(&mut way, &[(20.0, 0.0)], later).x, 20.0);
        let by = way.goes(
            Vec2::new(0.0, 9.0),
            true,
            2.0,
            later + Duration::from_millis(10),
        );
        assert_eq!(by, Vec2::new(0.0, 9.0));
    }

    /// A session with a program in it that prints what it is sent, having
    /// asked for the mouse or not.
    fn printing(w: &mut Workspace, mouse: bool) -> SessionId {
        let asks = if mouse { r"\033[?1000h\033[?1006h" } else { "" };
        let program = format!("printf '{asks}ready '; stty raw -echo; exec cat -uv");
        let argv = ["/bin/sh", "-c", &program].map(str::to_owned).to_vec();
        let cwd = Some(std::env::temp_dir());
        let id = w.spawn(Launch::Command { argv, cwd }).unwrap();
        w.activate(id);
        shows(w, id, "ready");
        id
    }

    fn shows(w: &mut Workspace, id: SessionId, text: &str) {
        let began = Instant::now();
        while w.slot(id).unwrap().session.text_cell(text).is_none() {
            assert!(began.elapsed() < Duration::from_secs(30), "no {text}");
            std::thread::sleep(Duration::from_millis(5));
            w.pump();
        }
        // (Where it stands is known once it has been drawn there.)
        let (_texture, view) = crate::headless::offscreen_target(&w.gpu, w.viewport);
        while w.shown_pose(w.slot(id).unwrap()).is_none() {
            assert!(began.elapsed() < Duration::from_secs(30), "it is not shown");
            w.render(&view).unwrap();
            w.pump();
        }
    }

    #[test]
    fn a_program_that_follows_the_mouse_is_scrolled_sideways_and_nothing_else_is() {
        let Some(mut w) = crate::workspace::dictating::tests::workspace() else {
            return;
        };
        let id = printing(&mut w, true);
        let line = w.layout.grid.cell_h as f32;
        let pose = w.active_pose();
        w.mouse_move(pose.x, pose.y);
        let now = Instant::now();
        // To the right by fingers, and to the left by a wheel with Shift held,
        // which is not said to be.
        w.fingers_in(Win::Main, Vec2::new(line * 2.5, 0.0), true, now);
        shows(&mut w, id, "^[[<67;");
        w.mods = Mods::SHIFT;
        w.notches_in(Win::Main, Vec2::new(-1.0, 0.0));
        shows(&mut w, id, "^[[<66;");
        w.mods = Mods::empty();
        // Nothing with a panel open, or over the stack; and down is down.
        w.open_settings();
        w.aside_in(Win::Main, line * 9.0);
        w.apply_settings(crate::settings::Action::Close);
        let sent = |w: &Workspace, what: &str| {
            let text = w.slot(id).unwrap().session.text_near_end(200);
            text.matches(what).count()
        };
        w.fingers_in(Win::Main, Vec2::new(line * 0.4, line * 2.5), true, now);
        shows(&mut w, id, "^[[<65;");
        // (Two steps and a half to the right, then three to the left.)
        assert_eq!((sent(&w, "[<67;"), sent(&w, "[<66;")), (2, 2));
        // A program that has not asked for the mouse is told nothing.
        let id = printing(&mut w, false);
        w.aside_in(Win::Main, line * 9.0);
        let slot = w.slot_mut(id).unwrap();
        let leave = slot.leave(false, Sent::Passing).unwrap();
        slot.session.text("end", leave);
        shows(&mut w, id, "end");
        assert!(
            !w.slot(id)
                .unwrap()
                .session
                .text_near_end(200)
                .contains("^[")
        );
    }

    #[test]
    fn whole_steps_are_counted_and_the_rest_is_kept() {
        let mut left = 0.0;
        let steps: i32 = (0..10).map(|_| whole(&mut left, 13.0, 30.0)).sum();
        assert_eq!((steps, left), (4, 10.0));
        assert_eq!(whole(&mut left, -45.0, 30.0), -1);
    }
}
