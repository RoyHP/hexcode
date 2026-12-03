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
    /// are now, at their largest, and two to a row (they shrink when the
    /// stack is full, down to the size at which two go side by side).
    pub stack_x: f32,
    pub stack_scale: f32,
    pub stack_scale_full: f32,
    pub stack_scale_pair: f32,
    /// Width of the column the stack is in, from the window's left edge;
    /// the width each of two previews in a row has, and the space between
    /// the two.
    pub stack_w: f32,
    pub pair_w: f32,
    pub pair_gap: f32,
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
    /// Where the stack starts, and where its last label may end for the
    /// button to come under it at the usual distance.
    stack_top: f32,
    stack_bottom: f32,
    /// How far down a stack that scrolls can be seen: to just above the
    /// button.
    stack_view_bottom: f32,
    stack_gap: f32,
    /// The height a preview would have, two to a row, if terminals were
    /// not made of whole rows and columns. It follows the window's size
    /// smoothly, where the real height goes in small steps.
    pair_h_smooth: f32,
}

/// How much of itself the space between two projects keeps in a full
/// stack, and the space between two sessions of one project.
const PROJECT_GAP_TIGHT: f32 = 0.6;
const ENTRY_GAP_TIGHT: f32 = 0.45;
/// The space between two previews in a row, in points: room for the mark
/// beside the right-hand one, and for a little glow.
const PAIR_GAP: f32 = 14.0;
/// Room between what can be seen of a scrolling stack and the button under
/// it, in points.
const BUTTON_CLEAR: f32 = 8.0;
/// In one column, previews may be this much under the size they have two
/// to a row: see `Layout::stack_rows`.
const FLOOR_SLACK: f32 = 0.9;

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
        let fit =
            |width: f32, tile: (f32, f32)| (width / tile.0).min(width * 0.72 / tile.1).min(1.0);
        let stack_scale = fit(preview_w, (tile_w, tile_h));
        // Two to a row, with a space between them.
        let pair_gap = (PAIR_GAP * scale).round();
        let pair_w = ((preview_w - pair_gap) / 2.0).floor().max(1.0);
        let stack_top = top_margin + (22.0 * scale).round();
        // The top of the button when it is at the foot of the column.
        let foot = h - margin - (10.0 * scale).round() - button_h;
        Self {
            grid,
            tile: (tile_w, tile_h),
            centers: [centre(0), centre(columns - 1)],
            stack_x: inset_left + preview_w / 2.0,
            stack_scale,
            stack_scale_full: stack_scale,
            stack_scale_pair: fit(pair_w, (tile_w, tile_h)),
            stack_w,
            pair_w,
            pair_gap,
            preview_left: inset_left,
            preview_w,
            label_scale: LABEL_SCALE,
            label_h,
            label_gap,
            stack_label_h: label_h,
            heading_scale: HEADING_SCALE,
            heading_h: (cell.height as f32 * HEADING_SCALE).round(),
            button_h,
            stack_top,
            // The button always has room below the last entry.
            stack_bottom: foot - stack_gap,
            stack_view_bottom: (foot - (BUTTON_CLEAR * scale).round()).max(stack_top),
            stack_gap,
            pair_h_smooth: area_h * fit(pair_w, (column_w, area_h)),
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
    /// previews under it, and each preview its label. Nothing ever lies
    /// over anything else.
    ///
    /// While it all fits, previews are full size, one under another, and
    /// spaced out. When it does not, the spaces close up a little, then
    /// all the previews are made smaller together, down to the size at
    /// which two go side by side. Past that they do go side by side: each
    /// project's sessions two to a row under its heading, in their order,
    /// an odd one alone at the left of the last row. When even that is
    /// not enough the stack is taller than what can be seen of it, and
    /// scrolls: the rows are given as they are before any scrolling.
    ///
    /// Which of these it is depends only on what there is to show and on
    /// the room: nothing about the stack changes the room it has. Whether
    /// one column will do is decided on a height for the previews that
    /// follows the window's size smoothly (see `pair_h_smooth`), so that a
    /// window being resized goes over to two columns once, and not back
    /// and forth as its terminals gain a row at a time. The real previews
    /// may be a shade taller than that; in one column they then go a
    /// little under their smallest size (`FLOOR_SLACK`) to fit.
    pub fn stack_rows(&self, groups: &[usize]) -> StackRows {
        let count = groups.len() as f32;
        let sessions: usize = groups.iter().sum();
        let label = self.label_gap + self.stack_label_h;
        let heading = self.heading_h + self.label_gap;
        let room = (self.stack_bottom - self.stack_top).max(0.0);
        let (full, pair) = (
            self.stack_scale_full,
            self.stack_scale_pair.min(self.stack_scale_full),
        );
        // The space between projects and between the rows of one project:
        // from full (`tight` 0) to as close as they go (1).
        let gaps = |tight: f32| {
            let closed = |keeps: f32| self.stack_gap * (1.0 - (1.0 - keeps) * tight);
            (closed(PROJECT_GAP_TIGHT), closed(ENTRY_GAP_TIGHT))
        };
        // The height of it all, `columns` previews to a row, each of them
        // `preview` high.
        let height = |columns: usize, preview: f32, tight: f32| {
            let (project, entry) = gaps(tight);
            let rows = |members: &usize| members.div_ceil(columns) as f32;
            count * heading
                + (count - 1.0).max(0.0) * project
                + groups.iter().map(|n| (rows(n) - 1.0).max(0.0)).sum::<f32>() * entry
                + groups.iter().map(rows).sum::<f32>() * (preview + label)
        };
        let tile = self.tile.1;
        let columns = if height(1, self.pair_h_smooth, 1.0) <= room {
            1
        } else {
            2
        };
        // In two columns the previews are the one size; in one they are
        // as large as fits.
        let (smallest, largest) = if columns == 1 {
            (pair * FLOOR_SLACK, full)
        } else {
            (pair, pair)
        };
        let (loose, close) = (
            height(columns, tile * largest, 0.0),
            height(columns, tile * largest, 1.0),
        );
        let (scale, tight) = if loose <= room {
            (largest, 0.0)
        } else if close <= room {
            (largest, (loose - room) / (loose - close).max(f32::EPSILON))
        } else if sessions > 0 {
            let fits = (room - height(columns, 0.0, 1.0)) / (sessions as f32 * tile);
            (fits.clamp(smallest, largest), 1.0)
        } else {
            (largest, 1.0)
        };
        let (project_gap, entry_gap) = gaps(tight);
        let preview = tile * scale;
        // Each preview has a place as wide as the column, or as half of
        // it. A preview made smaller keeps its left edge where it was, so
        // that it stays over the start of its label.
        let width = self.tile.0 * scale;
        let (cell_w, lefts, lead) = if columns == 1 {
            let lead = (self.preview_w - self.tile.0 * full).max(0.0) / 2.0;
            (self.preview_w, [self.preview_left; 2], lead)
        } else {
            let right = self.preview_left + self.pair_w + self.pair_gap;
            let lead = (self.pair_w - width).max(0.0) / 2.0;
            (self.pair_w, [self.preview_left, right], lead)
        };

        let mut headings = Vec::with_capacity(groups.len());
        let mut entries = Vec::with_capacity(sessions);
        let mut y = 0.0;
        for (index, &members) in groups.iter().enumerate() {
            if index > 0 {
                y += project_gap;
            }
            headings.push(self.stack_top + y + self.heading_h / 2.0);
            y += heading;
            for member in 0..members {
                let column = member % columns;
                if column == 0 && member > 0 {
                    y += preview + label + entry_gap;
                }
                entries.push((
                    lefts[column] + lead + width / 2.0,
                    self.stack_top + y + preview / 2.0,
                ));
            }
            if members > 0 {
                y += preview + label;
            }
        }
        // (Half a pixel over is only the arithmetic.)
        let scrolls = y > room + 0.5;
        StackRows {
            headings,
            entries,
            scale,
            columns,
            cell_w,
            lead,
            // The button follows the stack down to the foot of the column,
            // and stays there.
            end: if scrolls {
                self.stack_bottom + self.stack_gap
            } else if y > 0.0 {
                self.stack_top + y + self.stack_gap
            } else {
                self.stack_top
            },
            view: (self.stack_top, self.stack_view_bottom),
            // Scrolled to its end, a stack's last label is where the last
            // label of one that just fits is.
            content: if scrolls {
                y + (self.stack_view_bottom - self.stack_bottom).max(0.0)
            } else {
                y
            },
        }
    }
}

/// Where the rows of the side stack are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StackRows {
    /// Centre y of each project's heading, before any scrolling.
    pub headings: Vec<f32>,
    /// Centre of each preview, in the order of the stack, likewise.
    pub entries: Vec<(f32, f32)>,
    /// The scale of the previews.
    pub scale: f32,
    /// How many previews there are to a row, one or two; the width of the
    /// place each has to itself, and how far in from the left of its place
    /// a preview's own left edge is.
    pub columns: usize,
    pub cell_w: f32,
    pub lead: f32,
    /// Where whatever comes under the stack starts.
    pub end: f32,
    /// The top and bottom of the part of the column the rows are seen in.
    pub view: (f32, f32),
    /// The height of all the rows together. Where this is more than there
    /// is to see them in, the stack scrolls.
    pub content: f32,
}

impl StackRows {
    /// How far the stack can be scrolled: nothing, when all of it fits.
    pub fn overflow(&self) -> f32 {
        let over = self.content - (self.view.1 - self.view.0);
        if self.content > 0.0 && over > 0.5 {
            over
        } else {
            0.0
        }
    }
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

    /// Move it down by `dy`, and where it is going with it: what it is
    /// part of has been scrolled, and it goes along at once.
    pub fn shift(&mut self, dy: f32) {
        self.current[1] += dy;
        self.target[1] += dy;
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

    /// Which way a stack is laid out.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Stage {
        Full,
        Shrunk,
        Pairs,
        Scrolling,
    }

    fn stage(l: &Layout, rows: &StackRows) -> Stage {
        match (rows.columns, rows.overflow() > 0.0) {
            (1, false) if rows.scale == l.stack_scale_full => Stage::Full,
            (1, false) => Stage::Shrunk,
            (_, false) => Stage::Pairs,
            (_, true) => Stage::Scrolling,
        }
    }

    /// Left, top, right and bottom of a rectangle.
    type Rect = [f32; 4];

    fn overlap(a: &Rect, b: &Rect) -> bool {
        // (A hair of slack for the arithmetic.)
        let slack = 0.01;
        a[0] < b[2] - slack && b[0] < a[2] - slack && a[1] < b[3] - slack && b[1] < a[3] - slack
    }

    /// The place each preview takes with its label under it, and each
    /// heading.
    fn places(l: &Layout, rows: &StackRows) -> (Vec<Rect>, Vec<Rect>) {
        let preview = l.tile.1 * rows.scale;
        let label = l.label_gap + l.stack_label_h;
        let entries = rows
            .entries
            .iter()
            .map(|&(x, y)| {
                let left = x - l.tile.0 * rows.scale / 2.0 - rows.lead;
                let (top, bottom) = (y - preview / 2.0, y + preview / 2.0 + label);
                [left, top, left + rows.cell_w, bottom]
            })
            .collect();
        let headings = rows
            .headings
            .iter()
            .map(|&y| {
                let half = l.heading_h / 2.0;
                [
                    l.preview_left,
                    y - half,
                    l.preview_left + l.preview_w,
                    y + half,
                ]
            })
            .collect();
        (entries, headings)
    }

    /// Everything that holds of a stack however it is laid out.
    fn check(l: &Layout, groups: &[usize], height: f32) -> StackRows {
        let rows = l.stack_rows(groups);
        let what = format!("{groups:?} in {height}");
        let sessions: usize = groups.iter().sum();
        assert_eq!(rows.headings.len(), groups.len(), "{what}");
        assert_eq!(rows.entries.len(), sessions, "{what}");
        let (entries, headings) = places(l, &rows);
        // Nothing lies over anything else, either way.
        let all: Vec<&Rect> = entries.iter().chain(&headings).collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(!overlap(a, b), "{what}: {a:?} over {b:?}");
            }
        }
        // A preview is no wider than the place it has, and everything
        // keeps to the column.
        assert!(l.tile.0 * rows.scale <= rows.cell_w + 0.01, "{what}");
        for place in &all {
            assert!(place[0] >= l.preview_left - 0.01, "{what}");
            assert!(place[2] <= l.preview_left + l.preview_w + 0.01, "{what}");
            assert!(place[1] >= l.stack_top - 0.01, "{what}");
        }
        // Each project's heading is over its own sessions and under the
        // project before; its sessions go left to right, then down.
        let mut first = 0;
        for (group, &members) in groups.iter().enumerate() {
            let heading = &headings[group];
            if first > 0 {
                assert!(heading[1] >= entries[first - 1][3], "{what}");
            }
            for member in 0..members {
                let place = &entries[first + member];
                assert!(place[1] >= heading[3], "{what}");
                let (column, row) = (member % rows.columns, member / rows.columns);
                let start = &entries[first + row * rows.columns];
                assert_eq!(place[1], start[1], "{what}: a row is level");
                if column > 0 {
                    assert!(place[0] >= entries[first + member - 1][2], "{what}");
                } else {
                    let left = (place[0] - l.preview_left).abs();
                    assert!(left < 0.01, "{what}: rows start at the left");
                    if row > 0 {
                        assert!(place[1] >= entries[first + member - 1][3], "{what}");
                    }
                }
            }
            first += members;
        }
        // The size of the previews: the one size two to a row, and in one
        // column no smaller than that (but for the slack).
        let pair = l.stack_scale_pair;
        match rows.columns {
            1 => assert!(
                rows.scale >= pair * FLOOR_SLACK && rows.scale <= l.stack_scale_full,
                "{what}"
            ),
            2 => assert_eq!(rows.scale, pair, "{what}"),
            other => panic!("{what}: {other} columns"),
        }
        // The height is that of what there is, and the button is on the
        // screen under it.
        let bottom = entries
            .iter()
            .map(|place| place[3])
            .fold(l.stack_top, f32::max);
        let over = rows.overflow();
        if over > 0.0 {
            assert!((bottom - over - l.stack_bottom).abs() < 0.01, "{what}");
            assert_eq!(rows.end, l.stack_bottom + l.stack_gap, "{what}");
            assert!(rows.view.1 <= rows.end, "{what}");
        } else {
            assert!(
                (rows.content - (bottom - l.stack_top)).abs() < 0.01,
                "{what}"
            );
            assert!(bottom <= l.stack_bottom + 0.5, "{what}");
            assert!(rows.end >= bottom, "{what}");
        }
        assert_eq!(rows.view.0, l.stack_top);
        assert!(rows.end + l.button_h <= height, "{what}");
        rows
    }

    #[test]
    fn nothing_in_the_stack_overlaps_whatever_is_open() {
        for size in [
            (3200, 2000),
            (2880, 1600),
            (2000, 1040),
            (1200, 750),
            (1200, 500),
        ] {
            for scale in [1.0, 2.0] {
                let l = Layout::new(size, scale, 28.0 * scale, metrics(), 1);
                // One project with more and more sessions; more and more
                // projects with one each; and mixes of the two.
                check(&l, &[], size.1 as f32);
                for n in 1..=40 {
                    check(&l, &[n], size.1 as f32);
                    check(&l, &vec![1; n], size.1 as f32);
                    check(&l, &vec![3; n], size.1 as f32);
                    check(&l, &[n, 1, 2], size.1 as f32);
                    check(&l, &[1, n, 5, 2], size.1 as f32);
                }
            }
        }
        // And with two windows up, whose previews are tall and narrow.
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 2);
        for n in 1..=40 {
            check(&l, &[n, 2], 2000.0);
        }
    }

    #[test]
    fn a_few_sessions_are_full_size_and_spaced_out() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        let rows = check(&l, &[3], 2000.0);
        assert_eq!(stage(&l, &rows), Stage::Full);
        let label = l.label_gap + l.stack_label_h;
        let (first, second) = (rows.entries[0], rows.entries[1]);
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(first.0, l.stack_x) && near(second.0, l.stack_x));
        assert!(near(
            second.1 - first.1,
            l.preview_h() + label + l.stack_gap
        ));
        // The button comes under them at the same distance.
        let last = rows.entries[2].1 + l.preview_h() / 2.0 + label;
        assert!(near(rows.end, last + l.stack_gap));
        // Nothing open: nothing to place, and the button is at the top.
        let rows = check(&l, &[], 2000.0);
        assert!(rows.headings.is_empty() && rows.entries.is_empty());
        assert_eq!(stage(&l, &rows), Stage::Full);
        assert_eq!((rows.end, rows.content), (l.stack_top, 0.0));
    }

    #[test]
    fn a_fuller_stack_shrinks_then_pairs_up_then_scrolls() {
        for size in [(3200, 2000), (2400, 1500), (2000, 1040)] {
            let l = Layout::new(size, 2.0, 56.0, metrics(), 1);
            for shape in 0..3 {
                let groups = |n: usize| match shape {
                    0 => vec![n],
                    1 => vec![2; n],
                    _ => vec![n, 2, 1],
                };
                // With more sessions the stack only ever goes on to the
                // next way of fitting them, and it goes through them all.
                let stages: Vec<Stage> = (1..=60)
                    .map(|n| stage(&l, &check(&l, &groups(n), size.1 as f32)))
                    .collect();
                assert!(stages.is_sorted(), "{size:?} {shape}: {stages:?}");
                // (Three projects are too many to start at full size in
                // the smallest of these windows.)
                let first = if shape == 2 {
                    Stage::Shrunk
                } else {
                    Stage::Full
                };
                for wanted in [first, Stage::Shrunk, Stage::Pairs, Stage::Scrolling] {
                    assert!(stages.contains(&wanted), "{size:?} {shape}: no {wanted:?}");
                }
                // Two columns come after one of smaller previews, which
                // were never under the size they have two to a row (but
                // for the slack).
                let at = stages.iter().position(|s| *s == Stage::Pairs).unwrap();
                assert_eq!(stages[at - 1], Stage::Shrunk);
                for n in 1..=at {
                    let scale = l.stack_rows(&groups(n)).scale;
                    assert!(
                        scale >= l.stack_scale_pair * FLOOR_SLACK,
                        "{size:?} {shape}"
                    );
                }
            }
            // Projects of one session each gain nothing from a second
            // column: when they no longer fit in one, the stack scrolls,
            // laid out like any other that does.
            let stages: Vec<Stage> = (1..=60)
                .map(|n| stage(&l, &check(&l, &vec![1; n], size.1 as f32)))
                .collect();
            assert!(stages.is_sorted() && !stages.contains(&Stage::Pairs));
            assert_eq!(l.stack_rows(&[1; 60]).columns, 2);
        }
    }

    #[test]
    fn previews_are_never_smaller_than_two_to_a_row() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        // Two of them and the space between fill the width one has alone.
        let pair = l.tile.0 * l.stack_scale_pair;
        assert!(2.0 * pair + l.pair_gap <= l.preview_w);
        assert!(2.0 * pair + l.pair_gap > l.preview_w - 2.0);
        let share = l.stack_scale_pair / l.stack_scale_full;
        assert!((0.42..0.5).contains(&share), "{share}");
        // However many there are, that is the size they stay.
        for n in [20, 60, 200] {
            let rows = check(&l, &[n], 2000.0);
            assert_eq!((rows.columns, rows.scale), (2, l.stack_scale_pair));
            assert_eq!(stage(&l, &rows), Stage::Scrolling);
        }
    }

    #[test]
    fn two_to_a_row_keeps_the_order_and_puts_an_odd_one_at_the_left() {
        let l = Layout::new((2000, 1040), 2.0, 0.0, metrics(), 1);
        let rows = check(&l, &[5, 1, 2], 1040.0);
        assert_eq!(rows.columns, 2);
        let (left, right) = (rows.entries[0].0, rows.entries[1].0);
        assert_eq!(left, l.preview_left + l.pair_w / 2.0);
        assert_eq!(right, left + l.pair_w + l.pair_gap);
        // Five: two rows of two, and the fifth alone at the left.
        let xs: Vec<f32> = rows.entries.iter().map(|at| at.0).collect();
        assert_eq!(xs, [left, right, left, right, left, left, left, right]);
        let ys: Vec<f32> = rows.entries.iter().map(|at| at.1).collect();
        assert!(ys[0] == ys[1] && ys[2] == ys[3] && ys[6] == ys[7]);
        assert!(ys[1] < ys[2] && ys[3] < ys[4] && ys[4] < ys[5] && ys[5] < ys[6]);
        // A project with one session is laid out like the rest, and its
        // heading is still the width of the column.
        assert!(rows.headings[1] > ys[4] && rows.headings[1] < ys[5]);
    }

    #[test]
    fn a_stack_too_tall_to_see_says_how_tall_it_is() {
        let l = Layout::new((2000, 1040), 2.0, 0.0, metrics(), 1);
        let label = l.label_gap + l.stack_label_h;
        let heading = l.heading_h + l.label_gap;
        let preview = l.tile.1 * l.stack_scale_pair;
        // Twenty projects of three: two rows each, as close as they go.
        let rows = check(&l, &[3; 20], 1040.0);
        assert_eq!(stage(&l, &rows), Stage::Scrolling);
        let section = heading + 2.0 * (preview + label) + l.stack_gap * ENTRY_GAP_TIGHT;
        let all = 20.0 * section + 19.0 * l.stack_gap * PROJECT_GAP_TIGHT;
        let room = l.stack_bottom - l.stack_top;
        assert!((rows.overflow() - (all - room)).abs() < 0.1);
        // What is seen of it ends just above the button, which is at the
        // foot of the column.
        assert_eq!(rows.view, (l.stack_top, l.stack_view_bottom));
        assert!(rows.view.1 > l.stack_bottom && rows.view.1 < rows.end);
        let (_, y) = l.button_center(rows.end);
        assert!(y + l.button_h / 2.0 <= 1040.0);
    }

    #[test]
    fn the_button_follows_the_stack_down_to_the_foot_and_stays_there() {
        let l = Layout::new((3200, 2000), 2.0, 0.0, metrics(), 1);
        // With nothing stacked it sits at the top of the column.
        let (_, empty) = l.button_center(l.stack_rows(&[]).end);
        assert!(empty - l.button_h / 2.0 < 200.0);
        // It moves down as entries are added...
        let rows = l.stack_rows(&[3]);
        let (_, three) = l.button_center(rows.end);
        assert!(three > rows.entries[2].1 + l.preview_h() / 2.0);
        // ...and no further than the foot of the column, where it is
        // while the stack scrolls. (On the way it goes back up once, when
        // the stack goes over to two columns and is half as tall.)
        let foot = l.stack_bottom + l.stack_gap + l.button_h / 2.0;
        let mut last = empty;
        for n in 1..=60 {
            let rows = l.stack_rows(&[n]);
            let (_, y) = l.button_center(rows.end);
            assert!(y <= foot && y + l.button_h / 2.0 <= 2000.0, "{n}");
            assert!(rows.overflow() == 0.0 || y == foot, "{n}");
            assert!(y >= last || rows.columns == 2, "{n}");
            last = y;
        }
        assert_eq!(last, foot);
    }

    #[test]
    fn a_window_being_resized_changes_columns_once() {
        // The room grows a pixel at a time while the terminals, and with
        // them the previews, grow a row at a time. The stack must not go
        // back and forth between one column and two on the way.
        for groups in [vec![6], vec![9], vec![4, 3, 2], vec![1; 7], vec![12]] {
            for width in [2000, 2400, 3200] {
                let columns: Vec<usize> = (700..2600)
                    .map(|height| {
                        let l = Layout::new((width, height), 2.0, 56.0, metrics(), 1);
                        l.stack_rows(&groups).columns
                    })
                    .collect();
                let changes = columns.windows(2).filter(|pair| pair[0] != pair[1]).count();
                assert!(
                    changes <= 1,
                    "{groups:?} at {width} wide: {changes} changes"
                );
                // The same again gives the same: it is decided by what
                // there is and the room alone.
                let l = Layout::new((width, 1500), 2.0, 56.0, metrics(), 1);
                assert_eq!(l.stack_rows(&groups), l.stack_rows(&groups));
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
