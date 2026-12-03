//! Stage logic: what each session is doing, how the side stack is ordered,
//! where every tile sits, and how tiles animate between places.
//!
//! Nothing here touches the GPU or a terminal, so it is all unit-testable.

use std::time::{Duration, Instant};

use crate::{font::CellMetrics, hooks::HookEvent, session::Grid};

/// How long an awaiting session keeps its green glow. Matches the prompt
/// cache lifetime: past this, answering costs a full cache rewrite and
/// there is no longer a reason to hurry.
pub const AWAITING_GLOW: Duration = Duration::from_secs(5 * 60);
/// How long after a key that looked like an interrupt the program may go on
/// showing that it works before the key is taken not to have been one.
const INTERRUPT_SETTLES: Duration = Duration::from_millis(1500);
const PULSE_PERIOD: f32 = 1.8;

pub const GREEN: [f32; 3] = [0.20, 0.95, 0.45];
pub const ORANGE: [f32; 3] = [1.00, 0.55, 0.10];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No signal yet (not a Claude session, or hooks have not fired).
    Unknown,
    /// Started, nothing asked yet.
    Idle,
    /// Claude is working.
    Working,
    /// Claude finished or is blocked on a question; the user is up.
    Awaiting,
}

/// A key press as far as status tracking cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserKey {
    /// Enter or a digit: picks an option in a prompt.
    Confirm,
    /// Escape or Ctrl+C: cancels a prompt or interrupts a running turn.
    Cancel,
    Other,
}

/// Tracks one session's status from its hook events.
#[derive(Clone, Debug)]
pub struct Tracker {
    status: Status,
    since: Instant,
    /// Awaiting because of a permission or question prompt, as opposed to a
    /// finished turn. Holds the tool that asked, when known.
    ///
    /// No hook fires when the user answers such a prompt, so a confirming
    /// key press is taken as the answer.
    prompt: Option<Option<String>>,
    /// Status to return to when a compaction finishes.
    before_compact: Option<Status>,
    /// When the session's prompt cache goes cold, if Claude Code has said.
    /// The awaiting glow counts down to this; without it, to five minutes.
    cache_expiry: Option<Instant>,
    /// When a key was taken to have interrupted a running turn, which no
    /// hook confirms. Cleared by the next thing known for certain.
    interrupted: Option<Instant>,
}

/// What glow a tile should show right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub color: [f32; 3],
    pub intensity: f32,
    /// Fraction of the tile's edge the glow covers. An awaiting glow counts
    /// down its five minutes by retracting around the edge.
    pub progress: f32,
    /// The intensity varies with time and needs continuous redraws.
    pub animated: bool,
}

impl Glow {
    pub const NONE: Self = Self {
        color: [0.0; 3],
        intensity: 0.0,
        progress: 1.0,
        animated: false,
    };
}

impl Tracker {
    pub fn new(now: Instant) -> Self {
        Self {
            status: Status::Unknown,
            since: now,
            prompt: None,
            before_compact: None,
            cache_expiry: None,
            interrupted: None,
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    fn set(&mut self, status: Status, now: Instant) {
        // Re-announcements of the same state must not restart the clock.
        if self.status != status {
            self.status = status;
            self.since = now;
        }
        self.prompt = None;
        self.interrupted = None;
    }

    /// Apply a hook event. Returns true if the status changed.
    pub fn on_hook(&mut self, event: &HookEvent, now: Instant) -> bool {
        let before = self.status;
        let tool = event.tool_name.as_deref();
        match event.name.as_str() {
            "SessionStart" => {
                if event.source.as_deref() == Some("compact") {
                    // Compaction is over: back to whatever was going on.
                    if let Some(previous) = self.before_compact.take() {
                        self.set(previous, now);
                    }
                } else {
                    // A new or cleared conversation has nothing pending.
                    self.set(Status::Idle, now);
                }
            }
            "UserPromptSubmit" => self.set(Status::Working, now),
            "PreCompact" => {
                if self.before_compact.is_none() {
                    self.before_compact = Some(self.status);
                }
                self.set(Status::Working, now);
            }
            "PreToolUse" | "PostToolUse" | "PostToolUseFailure" => {
                let finished = event.name != "PreToolUse";
                match (&self.prompt, self.status) {
                    // A prompt is on screen. Only the tool that asked
                    // finishing means it was answered; other tools (parallel
                    // calls, subagents) say nothing about it.
                    (Some(asking), _) => {
                        let same_tool = asking.as_deref().is_some_and(|a| Some(a) == tool);
                        if finished && same_tool && !event.from_subagent {
                            self.set(Status::Working, now);
                        }
                    }
                    // Background subagents keep running after the main turn
                    // ends; that does not take the turn back from the user.
                    (None, Status::Awaiting) if event.from_subagent => {}
                    (None, _) => self.set(Status::Working, now),
                }
            }
            "PermissionRequest" => self.await_prompt(tool, now),
            "Stop" | "StopFailure" => self.set(Status::Awaiting, now),
            "Notification" => match event.notification_type.as_deref() {
                Some("permission_prompt" | "elicitation_dialog" | "agent_needs_input") => {
                    // Usually follows a PermissionRequest; keep its tool.
                    if self.prompt.is_none() {
                        self.await_prompt(None, now);
                    }
                }
                Some("idle_prompt") => {
                    if self.status != Status::Awaiting {
                        self.set(Status::Awaiting, now);
                    }
                }
                _ => {}
            },
            "SessionEnd" => self.set(Status::Unknown, now),
            _ => {}
        }
        self.status != before
    }

    fn await_prompt(&mut self, tool: Option<&str>, now: Instant) {
        self.set(Status::Awaiting, now);
        self.prompt = Some(tool.map(str::to_owned));
    }

    /// The user pressed a key in this session. Returns true if the status
    /// changed.
    pub fn on_user_key(&mut self, key: UserKey, now: Instant) -> bool {
        let before = self.status;
        match (self.status, self.prompt.is_some(), key) {
            // Answering a prompt lets the turn continue.
            (Status::Awaiting, true, UserKey::Confirm) => self.set(Status::Working, now),
            // Dismissing it hands the turn back: still awaiting, but as a
            // finished turn rather than an open question.
            (Status::Awaiting, true, UserKey::Cancel) => self.prompt = None,
            // Interrupting a running turn fires no hook. If the turn in
            // fact carries on, its next tool event says so.
            (Status::Working, _, UserKey::Cancel) => {
                self.set(Status::Awaiting, now);
                self.interrupted = Some(now);
            }
            _ => {}
        }
        self.status != before
    }

    /// The program still shows that it is working. If that is some time
    /// after a key that was taken to have interrupted it, the key did no
    /// such thing (it closed a menu, or cleared what was typed): the
    /// session is working, as it was. Returns true if the status changed.
    pub fn seen_working(&mut self, now: Instant) -> bool {
        match self.interrupted {
            Some(at)
                if self.status == Status::Awaiting
                    && now.saturating_duration_since(at) >= INTERRUPT_SETTLES =>
            {
                // Still on the strength of that key alone: if the mark
                // then goes with no word from the program, it had been
                // interrupted after all (see `seen_idle`).
                self.status = Status::Working;
                self.since = now;
                self.prompt = None;
                true
            }
            _ => false,
        }
    }

    /// The program no longer shows that it is working. If it was put back
    /// to working only because it went on showing so after a key that
    /// looked like an interrupt, the interrupt was real and slow to show.
    /// Returns true if the status changed.
    pub fn seen_idle(&mut self, now: Instant) -> bool {
        if self.status == Status::Working && self.interrupted.is_some() {
            self.set(Status::Awaiting, now);
            return true;
        }
        false
    }

    /// Whether a question the program asked is still open.
    pub fn asking(&self) -> bool {
        self.status == Status::Awaiting && self.prompt.is_some()
    }

    /// Move the start of the current status into the past.
    pub fn backdate(&mut self, by: Duration) {
        self.since = self.since.checked_sub(by).unwrap_or(self.since);
    }

    /// Say when the session's prompt cache expires (`None`: not known).
    pub fn set_cache_expiry(&mut self, at: Option<Instant>) {
        self.cache_expiry = at;
    }

    /// When the awaiting glow ends, counted from the start of the wait.
    fn glow_end(&self) -> Instant {
        self.cache_expiry.unwrap_or(self.since + AWAITING_GLOW)
    }

    /// When the awaiting glow runs out, if one is showing.
    pub fn glow_expiry(&self) -> Option<Instant> {
        (self.status == Status::Awaiting).then(|| self.glow_end())
    }

    fn awaiting_fresh(&self, now: Instant) -> bool {
        self.status == Status::Awaiting && now < self.glow_end()
    }

    /// How much the session wants attention: 0 is waiting for an answer, 1
    /// is working, 2 is neither.
    pub fn rank(&self, now: Instant) -> u8 {
        match self.status {
            // A question left open is waited on however long it has been.
            Status::Awaiting if self.prompt.is_some() || self.awaiting_fresh(now) => 0,
            Status::Working => 1,
            _ => 2,
        }
    }

    /// When this session entered its current status: the one that has
    /// waited longest is the one to jump to.
    pub fn since(&self) -> Instant {
        self.since
    }

    pub fn glow(&self, now: Instant, clock: f32) -> Glow {
        match self.status {
            Status::Working => Glow {
                color: ORANGE,
                intensity: 0.75,
                progress: 1.0,
                animated: false,
            },
            Status::Awaiting if self.awaiting_fresh(now) => {
                let end = self.glow_end();
                let left = end.saturating_duration_since(now);
                let whole = end
                    .saturating_duration_since(self.since)
                    .max(Duration::from_secs(1));
                let pulse = 0.5 + 0.5 * (clock * std::f32::consts::TAU / PULSE_PERIOD).sin();
                Glow {
                    color: GREEN,
                    intensity: 0.62 + 0.38 * pulse,
                    progress: (left.as_secs_f32() / whole.as_secs_f32()).clamp(0.0, 1.0),
                    animated: true,
                }
            }
            _ => Glow::NONE,
        }
    }
}

/// Where things go for a given window size. All values are physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Terminal grid shared by every session, so swapping never reflows.
    pub grid: Grid,
    /// Size of each terminal's texture.
    pub tile: (f32, f32),
    /// Centres of the full-size terminals: left and right column. With one
    /// column both are the same.
    pub centers: [(f32, f32); 2],
    /// Centre x of the side stack and the scale of its previews: as they
    /// are now, and at their largest (they shrink when the stack is full).
    pub stack_x: f32,
    pub stack_scale: f32,
    pub stack_scale_full: f32,
    /// Left edge and width of a preview, for placing its label.
    pub preview_left: f32,
    pub preview_w: f32,
    /// Scale of label text relative to terminal text, the height of a
    /// label line, and its distance below the preview.
    pub label_scale: f32,
    pub label_h: f32,
    pub label_gap: f32,
    /// Height of the label under a stack preview, and of the heading
    /// over each project's previews.
    pub stack_label_h: f32,
    pub heading_scale: f32,
    pub heading_h: f32,
    /// Height of the new-session button under the stack.
    pub button_h: f32,
    stack_top: f32,
    stack_bottom: f32,
    stack_gap: f32,
}

/// How large labels are drawn, against the terminal's own text: the titles
/// and tags above a window and the titles under the previews; and the
/// projects' headings in the stack, with their buttons, which are a size
/// up from those.
const LABEL_SCALE: f32 = 0.95;
const HEADING_SCALE: f32 = 1.05;

impl Layout {
    /// `columns` is how many sessions are shown at full size, side by
    /// side: one or two.
    pub fn new(
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
        cell: CellMetrics,
        columns: usize,
    ) -> Self {
        let (w, h) = (viewport.0 as f32, viewport.1 as f32);
        let margin = (14.0 * scale).round();
        let stack_w = (w * 0.16).clamp(170.0 * scale, 300.0 * scale).round();
        let pad = (8.0 * scale).round() as u32;

        let area_w = (w - stack_w - margin).max(1.0);
        // The active window's title sits in the strip above it.
        let label_h = (cell.height as f32 * LABEL_SCALE).round();
        let label_gap = (5.0 * scale).round();
        // The strip holds titles and tags, and sits below the window's own
        // title bar, which takes clicks for itself.
        let strip = label_h + 2.0 * label_gap;
        let top_margin = (top_inset + strip).max(margin / 2.0 + strip);
        let area_h = (h - top_margin - margin).max(1.0);
        let columns = columns.clamp(1, 2);
        let gap = margin;
        let column_w = ((area_w - gap * (columns - 1) as f32) / columns as f32)
            .floor()
            .max(1.0);
        let grid = Grid::fit(column_w as u32, area_h as u32, cell.width, cell.height, pad);
        let tile_w = (u32::from(grid.cols) * grid.cell_w + 2 * pad) as f32;
        let tile_h = (u32::from(grid.rows) * grid.cell_h + 2 * pad) as f32;

        // Snap the active tile's top-left to whole pixels so its texture
        // maps 1:1 onto the screen.
        let top = (top_margin + ((area_h - tile_h) / 2.0).max(0.0)).floor();
        let centre = |column: usize| {
            let left =
                (stack_w + column as f32 * (column_w + gap) + ((column_w - tile_w) / 2.0).max(0.0))
                    .floor();
            (left + tile_w / 2.0, top + tile_h / 2.0)
        };

        // Previews sit right of centre in their column: turning them brings
        // the left edge towards the viewer, and the aura needs room too.
        let inset_left = (34.0 * scale).round();
        let inset_right = (18.0 * scale).round();
        let preview_w = stack_w - inset_left - inset_right;
        let button_h = (34.0 * scale).round();
        let stack_gap = (22.0 * scale).round();
        // Previews fill the column's width unless that would make them
        // taller than is useful (narrow tiles, as in the two-column layout).
        let stack_scale = (preview_w / tile_w).min(preview_w * 0.72 / tile_h).min(1.0);
        Self {
            grid,
            tile: (tile_w, tile_h),
            centers: [centre(0), centre(columns - 1)],
            stack_x: inset_left + preview_w / 2.0,
            stack_scale,
            stack_scale_full: stack_scale,
            preview_left: inset_left,
            preview_w,
            label_scale: LABEL_SCALE,
            label_h,
            label_gap,
            stack_label_h: label_h,
            heading_scale: HEADING_SCALE,
            heading_h: (cell.height as f32 * HEADING_SCALE).round(),
            button_h,
            stack_top: top_margin + (22.0 * scale).round(),
            // The button always has room below the last entry.
            stack_bottom: h - margin - (10.0 * scale).round() - button_h - stack_gap,
            stack_gap,
        }
    }

    /// Centre of the new-session button, given where the stack ends.
    pub fn button_center(&self, end: f32) -> (f32, f32) {
        (self.stack_x, end + self.button_h / 2.0)
    }

    /// Where the first heading of the stack starts (with no sessions, where
    /// it would start).
    pub fn stack_top(&self) -> f32 {
        self.stack_top
    }

    /// Height of a stacked preview.
    pub fn preview_h(&self) -> f32 {
        self.tile.1 * self.stack_scale
    }

    /// Where everything in the side stack goes, given how many sessions
    /// each project has, top first. Each project has a heading with its
    /// previews under it.
    ///
    /// Previews are spaced out while they fit. When they do not, those of
    /// one project slide under one another, each still showing a strip of
    /// itself and its label; a project's last preview is never covered, as
    /// the next heading comes under it. When even that is not enough, all
    /// the previews are made smaller; past that, the strips go. With more
    /// projects than there is room for even so, the previews shrink to
    /// little more than marks, and at the last everything closes up: it
    /// always ends on the screen.
    pub fn stack_rows(&self, groups: &[usize]) -> StackRows {
        /// How much of a covered preview still shows, at the least.
        const STRIP: f32 = 0.3;
        /// Previews are not made smaller than this share of full size
        /// while covering them more would do...
        const SMALLEST: f32 = 0.3;
        /// ...and never smaller than this.
        const TINIEST: f32 = 0.1;
        let count = groups.len() as f32;
        let sessions: usize = groups.iter().sum();
        let covered = sessions.saturating_sub(groups.len()) as f32;
        let label = self.label_gap + self.stack_label_h;
        let heading = self.heading_h + self.label_gap;
        let gaps = (count - 1.0).max(0.0) * self.stack_gap;
        let room = (self.stack_bottom - self.stack_top).max(0.0);
        // What takes room whatever size the previews are, and how much
        // preview there is at the closest spacing.
        let fixed = count * heading + gaps + sessions as f32 * label;
        let previews = self.tile.1 * (count + covered * STRIP);
        let full = self.stack_scale_full;
        let mut scale = if previews > 0.0 && fixed + previews * full > room {
            ((room - fixed) / previews).clamp(full * SMALLEST, full)
        } else {
            full
        };
        let closest = self.label_gap;
        let step = if covered > 0.0 {
            let entry = self.tile.1 * scale + label;
            let free = room - count * (heading + entry) - gaps;
            (free / covered).clamp(closest, entry + self.stack_gap)
        } else {
            0.0
        };
        // Too many projects for that: what each one always shows (its
        // heading, one whole preview and a label) has to get smaller.
        let needed = |scale: f32| count * (heading + self.tile.1 * scale + label) + gaps;
        if count > 0.0 && needed(scale) + covered * step > room {
            let preview = (room - needed(0.0) - covered * closest) / count;
            scale = (preview / self.tile.1).clamp(full * TINIEST, scale);
        }
        let preview = self.tile.1 * scale;
        let entry = preview + label;

        // The top of each heading and preview, then squeezed together if
        // they still run past the bottom.
        let mut heading_tops = Vec::with_capacity(groups.len());
        let mut entry_tops = Vec::with_capacity(sessions);
        let mut y = 0.0;
        for (index, &members) in groups.iter().enumerate() {
            if index > 0 {
                y += self.stack_gap;
            }
            heading_tops.push(y);
            y += heading;
            for member in 0..members {
                entry_tops.push(y);
                y += if member + 1 < members { step } else { entry };
            }
        }
        let last = entry_tops.last().copied().unwrap_or(0.0);
        let squeeze = if y > room && last > 0.0 {
            ((room - entry).max(0.0) / last).min(1.0)
        } else {
            1.0
        };
        let end = if sessions > 0 {
            last * squeeze + entry + self.stack_gap
        } else {
            0.0
        };
        StackRows {
            headings: heading_tops
                .iter()
                .map(|top| self.stack_top + top * squeeze + self.heading_h / 2.0)
                .collect(),
            entries: entry_tops
                .iter()
                .map(|top| self.stack_top + top * squeeze + preview / 2.0)
                .collect(),
            scale,
            end: self.stack_top + end,
        }
    }
}

/// Where the rows of the side stack are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StackRows {
    /// Centre y of each project's heading.
    pub headings: Vec<f32>,
    /// Centre y of each preview, in the order of the stack.
    pub entries: Vec<f32>,
    /// The scale of the previews.
    pub scale: f32,
    /// Where whatever comes under the stack starts.
    pub end: f32,
}

/// Animated placement of a tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub scale: f32,
    pub dim: f32,
}

impl Pose {
    fn to_array(self) -> [f32; 5] {
        [self.x, self.y, self.z, self.scale, self.dim]
    }

    fn from_array(a: [f32; 5]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
            scale: a[3],
            dim: a[4],
        }
    }
}

const STIFFNESS: f32 = 210.0;
const DAMPING: f32 = 26.0;
/// Per-component thresholds below which motion counts as finished.
const SETTLE: [f32; 5] = [0.3, 0.3, 0.3, 0.0005, 0.004];

/// Spring-driven motion towards a target pose.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    current: [f32; 5],
    velocity: [f32; 5],
    target: [f32; 5],
    settled: bool,
}

impl Motion {
    pub fn at(pose: Pose) -> Self {
        let a = pose.to_array();
        Self {
            current: a,
            velocity: [0.0; 5],
            target: a,
            settled: true,
        }
    }

    pub fn set_target(&mut self, pose: Pose) {
        let target = pose.to_array();
        if target != self.target {
            self.target = target;
            self.settled = false;
        }
    }

    /// Jump straight to the target, e.g. after a window resize.
    pub fn snap(&mut self) {
        self.current = self.target;
        self.velocity = [0.0; 5];
        self.settled = true;
    }

    pub fn pose(&self) -> Pose {
        Pose::from_array(self.current)
    }

    /// Where the motion will come to rest.
    pub fn target(&self) -> Pose {
        Pose::from_array(self.target)
    }

    pub fn settled(&self) -> bool {
        self.settled
    }

    /// Whether the tile is as good as where it is going and the size it
    /// will be, whatever its shade is still doing: near enough to be
    /// pointed at and clicked.
    pub fn placed(&self) -> bool {
        self.settled
            || (0..4).all(|i| {
                (self.target[i] - self.current[i]).abs() <= if i == 3 { 0.004 } else { 2.0 }
            })
    }

    /// Advance by `dt` seconds. Returns true while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled {
            return false;
        }
        // Fixed substeps keep the spring stable when frames are slow.
        let mut left = dt.clamp(0.0, 0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            for i in 0..5 {
                let accel =
                    STIFFNESS * (self.target[i] - self.current[i]) - DAMPING * self.velocity[i];
                self.velocity[i] += accel * h;
                self.current[i] += self.velocity[i] * h;
            }
            left -= h;
        }
        let done = (0..5).all(|i| {
            (self.target[i] - self.current[i]).abs() <= SETTLE[i]
                && self.velocity[i].abs() <= SETTLE[i] * 20.0
        });
        if done {
            self.snap();
        }
        !done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(name: &str, kind: Option<&str>) -> HookEvent {
        HookEvent {
            session: 1,
            name: name.into(),
            notification_type: kind.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn turn_lifecycle() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        assert_eq!(t.status(), Status::Unknown);
        t.on_hook(&event("SessionStart", None), t0);
        assert_eq!(t.status(), Status::Idle);
        assert_eq!(t.glow(t0, 0.0), Glow::NONE);

        t.on_hook(&event("UserPromptSubmit", None), t0);
        assert_eq!(t.status(), Status::Working);
        assert_eq!(t.glow(t0, 0.0).color, ORANGE);
        assert_eq!(t.rank(t0), 1);

        t.on_hook(&event("Stop", None), t0);
        assert_eq!(t.status(), Status::Awaiting);
        assert_eq!(t.glow(t0, 0.0).color, GREEN);
        assert_eq!(t.rank(t0), 0);
    }

    #[test]
    fn awaiting_glow_follows_a_reported_cache_expiry() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("Stop", None), t0);
        // A one-hour cache: still glowing long after five minutes.
        let hour = Duration::from_secs(3600);
        t.set_cache_expiry(Some(t0 + hour));
        let later = t0 + hour / 2;
        assert_eq!(t.glow(later, 0.0).color, GREEN);
        assert!((t.glow(later, 0.0).progress - 0.5).abs() < 1e-3);
        assert_eq!(t.glow_expiry(), Some(t0 + hour));
        assert_eq!(t.glow(t0 + hour + Duration::from_secs(1), 0.0), Glow::NONE);
        // A cache that is already cold: nothing to count down.
        t.set_cache_expiry(Some(t0));
        assert_eq!(t.glow(t0 + Duration::from_secs(1), 0.0), Glow::NONE);
        // Not known: five minutes, as before.
        t.set_cache_expiry(None);
        assert_eq!(t.glow(t0 + Duration::from_secs(60), 0.0).color, GREEN);
    }

    #[test]
    fn an_open_question_is_waited_on_however_long() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&event("PermissionRequest", None), t0);
        assert_eq!(t.status(), Status::Awaiting);
        // Long after a finished turn's glow would have gone out, a
        // question still open is the first thing to jump to.
        let later = t0 + AWAITING_GLOW * 3;
        assert_eq!(t.rank(later), 0);
    }

    #[test]
    fn a_key_that_did_not_interrupt_is_taken_back() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        // Escape while a turn runs is taken as an interrupt…
        assert!(t.on_user_key(UserKey::Cancel, t0));
        assert_eq!(t.status(), Status::Awaiting);
        // …for a moment the program may still show that it works…
        assert!(!t.seen_working(t0 + Duration::from_millis(300)));
        assert_eq!(t.status(), Status::Awaiting);
        // …but if it goes on doing so, it was not interrupted.
        assert!(t.seen_working(t0 + Duration::from_secs(2)));
        assert_eq!(t.status(), Status::Working);
        // Unless the mark then goes without a word: it was only slow.
        assert!(t.seen_idle(t0 + Duration::from_secs(4)));
        assert_eq!(t.status(), Status::Awaiting);
        assert!(!t.seen_working(t0 + Duration::from_secs(9)));
        // A turn known to be running is not ended by a title without the
        // mark.
        t.on_hook(
            &event("UserPromptSubmit", None),
            t0 + Duration::from_secs(10),
        );
        assert!(!t.seen_idle(t0 + Duration::from_secs(11)));
        assert_eq!(t.status(), Status::Working);
        // A turn that really ended is not turned back on by a stale mark.
        t.on_hook(&event("Stop", None), t0 + Duration::from_secs(3));
        assert!(!t.seen_working(t0 + Duration::from_secs(9)));
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn awaiting_glow_expires_after_five_minutes() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("Stop", None), t0);
        assert_eq!(t.glow(t0, 0.0).progress, 1.0);
        let halfway = t0 + AWAITING_GLOW / 2;
        assert!((t.glow(halfway, 0.0).progress - 0.5).abs() < 1e-3);
        let almost = t0 + AWAITING_GLOW - Duration::from_secs(30);
        assert!(t.glow(almost, 0.0).intensity > 0.5);
        assert!((t.glow(almost, 0.0).progress - 0.1).abs() < 1e-3);
        assert_eq!(t.rank(almost), 0);

        let after = t0 + AWAITING_GLOW + Duration::from_secs(1);
        assert_eq!(t.glow(after, 0.0), Glow::NONE);
        assert_eq!(t.rank(after), 2);
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn repeated_notifications_do_not_restart_the_clock() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("Stop", None), t0);
        let later = t0 + Duration::from_secs(60);
        t.on_hook(&event("Notification", Some("idle_prompt")), later);
        assert_eq!(t.glow_expiry(), Some(t0 + AWAITING_GLOW));
    }

    #[test]
    fn answering_a_permission_prompt_resumes_work() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("PreToolUse", None), t0);
        t.on_hook(&event("PermissionRequest", None), t0);
        assert_eq!(t.status(), Status::Awaiting);
        // Moving the selection is not an answer.
        assert!(!t.on_user_key(UserKey::Other, t0));
        assert_eq!(t.status(), Status::Awaiting);
        assert!(t.on_user_key(UserKey::Confirm, t0));
        assert_eq!(t.status(), Status::Working);

        // Typing after a finished turn is not an answer; only the prompt
        // submission hook means work resumed.
        t.on_hook(&event("Stop", None), t0);
        assert!(!t.on_user_key(UserKey::Confirm, t0));
        assert_eq!(t.status(), Status::Awaiting);
    }

    fn tool_event(name: &str, tool: &str, from_subagent: bool) -> HookEvent {
        HookEvent {
            session: 1,
            name: name.into(),
            tool_name: Some(tool.into()),
            from_subagent,
            ..Default::default()
        }
    }

    #[test]
    fn a_pending_prompt_survives_unrelated_tool_activity() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&tool_event("PreToolUse", "Bash", false), t0);
        t.on_hook(&tool_event("PermissionRequest", "Bash", false), t0);
        // The follow-up notification must not forget which tool asked.
        t.on_hook(&event("Notification", Some("permission_prompt")), t0);

        // A parallel tool, or a subagent's use of the same tool, finishing
        // says nothing about the prompt.
        t.on_hook(&tool_event("PostToolUse", "Read", false), t0);
        t.on_hook(&tool_event("PostToolUse", "Bash", true), t0);
        t.on_hook(&tool_event("PreToolUse", "Grep", false), t0);
        assert_eq!(t.status(), Status::Awaiting);

        // The asking tool finishing means the prompt was answered.
        t.on_hook(&tool_event("PostToolUse", "Bash", false), t0);
        assert_eq!(t.status(), Status::Working);
    }

    #[test]
    fn cancelling_hands_the_turn_back() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        // Escape on a permission prompt: still the user's turn, and later
        // key presses are no longer treated as answers.
        t.on_hook(&tool_event("PermissionRequest", "Bash", false), t0);
        t.on_user_key(UserKey::Cancel, t0);
        assert_eq!(t.status(), Status::Awaiting);
        assert!(!t.on_user_key(UserKey::Confirm, t0));

        // Interrupting a running turn fires no Stop hook.
        t.on_hook(&event("UserPromptSubmit", None), t0);
        assert!(t.on_user_key(UserKey::Cancel, t0));
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn background_subagents_do_not_take_the_turn_back() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&event("Stop", None), t0);
        t.on_hook(&tool_event("PreToolUse", "Bash", true), t0);
        t.on_hook(&tool_event("PostToolUse", "Bash", true), t0);
        assert_eq!(t.status(), Status::Awaiting);
    }

    #[test]
    fn compaction_returns_to_the_previous_status() {
        let t0 = Instant::now();
        let mut t = Tracker::new(t0);
        let compacted = HookEvent {
            session: 1,
            name: "SessionStart".into(),
            source: Some("compact".into()),
            ..Default::default()
        };
        // Manual /compact while it is the user's turn.
        t.on_hook(&event("Stop", None), t0);
        t.on_hook(&event("PreCompact", None), t0);
        assert_eq!(t.status(), Status::Working);
        t.on_hook(&compacted, t0);
        assert_eq!(t.status(), Status::Awaiting);

        // Automatic compaction in the middle of a turn.
        t.on_hook(&event("UserPromptSubmit", None), t0);
        t.on_hook(&event("PreCompact", None), t0);
        t.on_hook(&compacted, t0);
        assert_eq!(t.status(), Status::Working);
    }

    fn metrics() -> CellMetrics {
        CellMetrics {
            width: 16,
            height: 34,
            baseline: 26.0,
            underline_y: 29.0,
            strike_y: 18.0,
            stroke: 2.0,
        }
    }

    #[test]
    fn active_tile_is_pixel_aligned_and_inside_the_window() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let left = l.centers[0].0 - l.tile.0 / 2.0;
        let top = l.centers[0].1 - l.tile.1 / 2.0;
        assert_eq!(left.fract(), 0.0);
        assert_eq!(top.fract(), 0.0);
        assert!(left >= l.preview_left + l.preview_w);
        assert!(left + l.tile.0 <= 3200.0);
        assert!(top + l.tile.1 <= 2000.0);
    }

    #[test]
    fn two_columns_sit_side_by_side_inside_the_window() {
        let one = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let two = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 2);
        assert_eq!(one.centers[0], one.centers[1]);
        // Each column is narrower than the single window, and just as tall.
        assert!(two.grid.cols < one.grid.cols / 2 + 1);
        assert_eq!(two.grid.rows, one.grid.rows);
        let (left, right) = (two.centers[0], two.centers[1]);
        let half = two.tile.0 / 2.0;
        assert!(left.0 + half < right.0 - half, "columns overlap");
        assert!(right.0 + half <= 3200.0);
        assert_eq!((left.0 - half).fract(), 0.0);
        assert_eq!((right.0 - half).fract(), 0.0);
        // Previews of narrow tiles are capped in height.
        assert!(two.preview_h() <= two.preview_w * 0.72 + 1.0);
    }

    #[test]
    fn stack_spreads_then_overlaps() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let full = l.preview_h();
        let label = l.label_gap + l.stack_label_h;
        // A few entries keep their natural spacing and size.
        let rows = l.stack_rows(&[3]);
        assert_eq!(rows.scale, l.stack_scale_full);
        assert!(rows.entries[1] - rows.entries[0] > full + label);
        assert!(rows.headings[0] + l.heading_h / 2.0 < rows.entries[0] - full / 2.0);
        // Many compress, and shrink, so the last still fits in the window.
        let rows = l.stack_rows(&[30]);
        let preview = l.tile.1 * rows.scale;
        assert!(rows.scale < l.stack_scale_full);
        assert!(rows.entries[29] + preview / 2.0 + label <= 2000.0);
        assert!(rows.entries[1] - rows.entries[0] < preview);
    }

    #[test]
    fn each_project_has_a_heading_over_its_previews() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let label = l.label_gap + l.stack_label_h;
        for groups in [vec![2, 3, 1], vec![1; 6], vec![4, 4, 4], vec![9, 1]] {
            let rows = l.stack_rows(&groups);
            let sessions: usize = groups.iter().sum();
            assert_eq!(rows.headings.len(), groups.len());
            assert_eq!(rows.entries.len(), sessions);
            let preview = l.tile.1 * rows.scale;
            let mut first = 0;
            for (group, &members) in groups.iter().enumerate() {
                let last = first + members - 1;
                // The heading is clear of its first preview...
                let heading = rows.headings[group];
                assert!(heading + l.heading_h / 2.0 <= rows.entries[first] - preview / 2.0);
                // ...and of the label under the project before, whose last
                // preview is never covered.
                if group > 0 {
                    let above = rows.entries[first - 1] + preview / 2.0 + label;
                    assert!(heading - l.heading_h / 2.0 >= above, "{groups:?}");
                }
                // Within a project each preview shows at least a strip of
                // itself and its label.
                for pair in rows.entries[first..=last].windows(2) {
                    assert!(pair[1] - pair[0] >= preview * 0.29 + label, "{groups:?}");
                }
                first += members;
            }
            // And it all fits.
            assert!(rows.end + l.button_h <= 2000.0, "{groups:?}");
        }
        // Nothing open: nothing to place, and the button is at the top.
        let rows = l.stack_rows(&[]);
        assert!(rows.headings.is_empty() && rows.entries.is_empty());
        assert_eq!(rows.scale, l.stack_scale_full);
    }

    #[test]
    fn new_session_button_follows_the_stack_and_stays_on_screen() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        // With nothing stacked it sits at the top of the column.
        let (_, empty) = l.button_center(l.stack_rows(&[]).end);
        assert!(empty - l.button_h / 2.0 < 200.0);
        // It moves down as entries are added...
        let rows = l.stack_rows(&[3]);
        let (_, three) = l.button_center(rows.end);
        assert!(three > rows.entries[2] + l.preview_h() / 2.0);
        // ...and still fits when the stack is packed tight.
        let (_, many) = l.button_center(l.stack_rows(&[30]).end);
        assert!(many + l.button_h / 2.0 <= 2000.0);
        // However many projects there are, and whatever the window.
        for size in [(3200, 2000), (2880, 1600), (1200, 500)] {
            let l = Layout::new(size, 2.0, 0.0, metrics(), 1);
            for groups in [
                vec![1; 8],
                vec![1; 12],
                vec![1; 40],
                vec![3; 15],
                vec![30, 1, 1],
            ] {
                let rows = l.stack_rows(&groups);
                let (_, y) = l.button_center(rows.end);
                assert!(y + l.button_h / 2.0 <= size.1 as f32, "{size:?} {groups:?}");
                // In order, top to bottom, and none above the top.
                assert!(rows.entries.windows(2).all(|pair| pair[0] <= pair[1]));
                assert!(rows.headings.windows(2).all(|pair| pair[0] <= pair[1]));
                assert!(rows.headings[0] >= l.stack_top);
            }
        }
    }

    #[test]
    fn motion_reaches_its_target_and_stops() {
        let start = Pose {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            scale: 0.2,
            dim: 0.2,
        };
        let end = Pose {
            x: 900.0,
            y: 500.0,
            z: 0.0,
            scale: 1.0,
            dim: 0.0,
        };
        let mut m = Motion::at(start);
        m.set_target(end);
        let mut steps = 0;
        while m.step(1.0 / 60.0) {
            steps += 1;
            assert!(steps < 600, "spring never settled");
        }
        assert_eq!(m.pose(), end);
        assert!(m.settled());
    }
}
