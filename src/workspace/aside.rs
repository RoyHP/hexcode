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
/// How soon after the fingers have left it runs on by itself, if it does: the
/// window says that it begins then as well. (At once; but the app may have had
/// a picture to draw in between.)
const RUNS_ON: Duration = ANOTHER;
/// How far to the side, in points, one may have gone that only began crooked:
/// what it went down meanwhile is given back all at once, and would be a jump
/// for one that has been going to the side for a while.
const CROOKED: f32 = 30.0;

/// What the window says of a scroll with each bit of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Begins,
    Goes,
    Ends,
}

/// A scroll on a trackpad: which way it goes, once that is told.
#[derive(Debug, Default)]
pub(super) struct Way {
    last: Option<Instant>,
    /// How far it has gone, either way, and to which side, before it was told.
    gone: Vec2,
    held: f32,
    aside: Option<bool>,
    /// How far since it was told that it goes to the side, either way; and how
    /// far down in all.
    since: Vec2,
    down: f32,
    /// When the fingers left, and whether it runs on by itself now.
    left: Option<Instant>,
    runs_on: bool,
}

impl Way {
    /// So far more has it gone, over something that can go to the side or not.
    /// What of that is for what is scrolled. Until it is told which way it
    /// goes, and wherever nothing goes to the side, up and down goes on as it
    /// comes.
    fn goes(&mut self, by: Vec2, phase: Phase, can: bool, scale: f32, now: Instant) -> Vec2 {
        let within = |then: Instant, long| now.saturating_duration_since(then) <= long;
        let begins = phase == Phase::Begins;
        // (It keeps its way as it runs on, however it was bent at the end.)
        let runs_on = begins && self.left.is_some_and(|left| within(left, RUNS_ON));
        let same = self.last.is_some_and(|last| within(last, ANOTHER));
        // (Nor is it another because something kept the app for a moment.)
        if begins && !runs_on || !same && !runs_on && !self.runs_on {
            *self = Self::default();
        }
        self.last = Some(now);
        self.runs_on |= runs_on;
        if runs_on {
            // (Or the fingers are back that soon, to go down: that is told anew.)
            (self.gone, self.since, self.down) = (Vec2::ZERO, Vec2::ZERO, 0.0);
        }
        self.left = (phase == Phase::Ends && !self.runs_on).then_some(now);
        let down = Vec2::new(0.0, by.y);
        if !can {
            return down;
        }
        let told = TOLD * scale;
        match self.aside {
            Some(false) => down,
            None => {
                self.gone += by.abs();
                self.held += by.x;
                if self.gone.max_element() < told {
                    return down;
                }
                let aside = self.gone.x > ASIDE * self.gone.y;
                self.aside = Some(aside);
                self.down = by.y;
                if aside {
                    Vec2::new(self.held, 0.0)
                } else {
                    down
                }
            }
            Some(true) => {
                self.since += by.abs();
                self.down += by.y;
                // It only began crooked, and is down after all: with what was
                // kept from it meanwhile.
                let aside = self.gone.x + self.since.x;
                if self.since.y >= told && self.since.y > ASIDE * aside {
                    self.aside = Some(false);
                    let back = aside <= CROOKED * scale;
                    return Vec2::new(0.0, if back { self.down } else { by.y });
                }
                Vec2::new(by.x, 0.0)
            }
        }
    }
}

impl Workspace {
    /// Two fingers moved over a window by so far, in physical pixels: positive
    /// is towards the right and the bottom of what is scrolled.
    pub fn fingers_in(&mut self, win: Win, by: Vec2, phase: Phase, now: Instant) {
        let can = self.can_go_aside(win);
        let by = self.way.goes(by, phase, can, self.scale, now);
        if by.y != 0.0 {
            self.scroll_in(win, by.y);
        }
        if by.x != 0.0 {
            self.aside_in(win, by.x);
        }
    }

    /// Whether what is under the pointer in a window is a program that can be
    /// scrolled sideways.
    fn can_go_aside(&self, win: Win) -> bool {
        if self.viewer_over(win) {
            return false;
        }
        let on = match win {
            Win::Main if self.panel_open() || self.over_stack() => None,
            Win::Main => (self.active).filter(|_| self.active_point(self.mouse, false).is_some()),
            Win::Pop(id) => Some(id).filter(|id| self.pop_on_terminal(*id)),
            Win::Adjutant => None,
        };
        let guard_on = self.options.config.billing_guard;
        on.and_then(|id| self.slot(id))
            .is_some_and(|slot| slot.session.wants_mouse() && !slot.guarded(guard_on))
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
            Win::Adjutant => self.adjutant_line(),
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
            // (Nothing there goes sideways.)
            Win::Adjutant => {}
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
                way.goes(Vec2::new(*x, *y), Phase::Goes, true, 2.0, now)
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
        let soon = later + Duration::from_millis(10);
        let by = way.goes(Vec2::new(0.0, 9.0), Phase::Begins, true, 2.0, soon);
        assert_eq!(by, Vec2::new(0.0, 9.0));
    }

    /// The same, each bit with what the window says of it.
    fn said(way: &mut Way, can: bool, moves: &[(f32, f32, Phase)]) -> Vec2 {
        let mut now = Instant::now();
        let bits = moves.iter().map(|(x, y, phase)| {
            now += Duration::from_millis(8);
            way.goes(Vec2::new(*x, *y), *phase, can, 2.0, now)
        });
        bits.sum()
    }

    #[test]
    fn a_scroll_that_only_begins_crooked_goes_down_all_the_way() {
        let mut moves = vec![(5.0, 1.0, Phase::Begins), (5.0, 1.0, Phase::Goes)];
        moves.extend([(0.0, 20.0, Phase::Goes); 30]);
        let gone = said(&mut Way::default(), true, &moves);
        // Nothing of the way down is lost, and next to nothing goes aside.
        assert_eq!(gone, Vec2::new(10.0, 602.0));
        // Over what cannot go aside it is down from the first.
        assert_eq!(
            said(&mut Way::default(), false, &moves),
            Vec2::new(0.0, 602.0)
        );
        assert_eq!(said(&mut Way::default(), false, &moves[..2]).y, 2.0);
    }

    #[test]
    fn a_scroll_keeps_its_way_as_it_runs_on_and_the_next_one_has_its_own() {
        // Down, bent aside as the fingers leave; and on by itself, which the
        // window calls a beginning.
        let mut down = vec![(0.0, 2.0, Phase::Begins), (1.0, 14.0, Phase::Goes)];
        down.extend([(5.0, 14.0, Phase::Goes), (9.0, 6.0, Phase::Goes)]);
        down.push((0.0, 0.0, Phase::Ends));
        down.push((12.0, 7.0, Phase::Begins));
        down.extend([(11.0, 6.0, Phase::Goes); 40]);
        let mut way = Way::default();
        assert_eq!(said(&mut way, true, &down), Vec2::new(0.0, 283.0));
        // It ends, and at once there is another, to the side; which keeps its
        // way as well.
        let mut aside = vec![(0.0, 0.0, Phase::Ends), (0.0, 0.0, Phase::Begins)];
        aside.extend([(10.0, 1.0, Phase::Goes); 20]);
        aside.extend([(0.0, 0.0, Phase::Ends), (8.0, 9.0, Phase::Begins)]);
        aside.extend([(8.0, 1.0, Phase::Goes); 20]);
        let all: Vec<_> = down.iter().chain(&aside).copied().collect();
        let gone = said(&mut Way::default(), true, &all);
        assert_eq!(gone.x, 368.0);
        assert!((283.0..=285.0).contains(&gone.y), "{gone}");
    }

    #[test]
    fn a_scroll_keeps_its_way_though_the_app_was_kept_for_a_moment() {
        let start = Instant::now();
        let mut way = Way::default();
        let mut now = start;
        let mut go = |way: &mut Way, wait: u64, by: (f32, f32), phase| {
            now += Duration::from_millis(wait);
            way.goes(by.into(), phase, true, 2.0, now)
        };
        go(&mut way, 0, (0.0, 20.0), Phase::Begins);
        go(&mut way, 8, (0.0, 0.0), Phase::Ends);
        // It runs on, said late; and is held up on the way as well.
        for (wait, phase) in [(120, Phase::Begins), (8, Phase::Goes), (400, Phase::Goes)] {
            let by = go(&mut way, wait, (12.0, 7.0), phase);
            assert_eq!(by, Vec2::new(0.0, 7.0), "{wait}");
        }
        go(&mut way, 8, (0.0, 0.0), Phase::Ends);
        // The next is another, however soon.
        let by = go(&mut way, 8, (12.0, 1.0), Phase::Begins);
        assert_eq!(by, Vec2::new(12.0, 0.0));
    }

    #[test]
    fn a_swipe_down_right_after_one_aside_goes_down() {
        // Aside, to a stop, and off; and back at once, to go down.
        let mut moves = vec![(10.0, 0.0, Phase::Begins)];
        moves.extend([(10.0, 0.0, Phase::Goes); 30]);
        moves.extend([(0.0, 0.0, Phase::Ends), (0.0, 1.0, Phase::Begins)]);
        moves.extend([(0.0, 20.0, Phase::Goes); 15]);
        let gone = said(&mut Way::default(), true, &moves);
        assert_eq!(gone, Vec2::new(310.0, 301.0));
    }

    #[test]
    fn one_that_went_aside_for_long_turns_down_without_a_jump() {
        let mut moves = vec![(10.0, 0.0, Phase::Begins)];
        moves.extend([(10.0, 1.0, Phase::Goes); 60]);
        let mut way = Way::default();
        assert_eq!(said(&mut way, true, &moves), Vec2::new(610.0, 0.0));
        let mut now = way.last.unwrap();
        let mut most = 0.0f32;
        for _ in 0..200 {
            now += Duration::from_millis(8);
            let by = way.goes(Vec2::new(0.0, 20.0), Phase::Goes, true, 2.0, now);
            most = most.max(by.y);
        }
        assert_eq!(most, 20.0);
    }

    #[test]
    fn what_cannot_go_sideways_is_scrolled_down_by_a_crooked_swipe() {
        let Some(mut w) = crate::workspace::dictating::tests::workspace() else {
            return;
        };
        let program = "seq 1 600; exec cat".to_owned();
        let argv = ["/bin/sh".to_owned(), "-c".to_owned(), program].to_vec();
        let cwd = Some(std::env::temp_dir());
        let id = w.spawn(Launch::Command { argv, cwd }).unwrap();
        w.activate(id);
        shows(&mut w, id, "600");
        let pose = w.active_pose();
        w.mouse_move(pose.x, pose.y);
        let mut now = Instant::now();
        for (n, by) in [(5.0, -1.0), (5.0, -1.0)]
            .into_iter()
            .chain([(0.0, -20.0); 40])
            .enumerate()
        {
            let phase = if n == 0 { Phase::Begins } else { Phase::Goes };
            now += Duration::from_millis(8);
            w.fingers_in(Win::Main, by.into(), phase, now);
        }
        assert!(w.slot(id).unwrap().session.text_cell("600").is_none());
    }

    /// A session with a program in it that prints what it is sent, having
    /// asked for the mouse or not.
    fn printing(w: &mut Workspace, mouse: bool) -> SessionId {
        let asks = if mouse { r"\033[?1000h\033[?1006h" } else { "" };
        // (Nothing is sent before what is sent is no longer printed twice.)
        let program = format!("stty raw -echo; printf '{asks}ready '; exec cat -uv");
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
        w.fingers_in(Win::Main, Vec2::new(line * 2.5, 0.0), Phase::Begins, now);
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
        w.fingers_in(
            Win::Main,
            Vec2::new(line * 0.4, line * 2.5),
            Phase::Begins,
            now,
        );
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
