//! What the offscreen runner and the tests ask of the workspace: what
//! `dump` says of everything there is (each module says its own part of
//! it, and `describe` puts them together), the picture of a terminal, and
//! what stands in for time having passed or for a subscription.

use super::*;
use crate::hooks::Limit;

impl Workspace {
    /// Pretend a session entered its current status `by` earlier. For tests
    /// of time-dependent display such as the awaiting countdown.
    pub fn backdate(&mut self, id: SessionId, by: Duration) {
        if let Some(slot) = self.slot_mut(id) {
            slot.tracker.backdate(by);
        }
    }

    /// Have a session report usage windows as if in a status-line update
    /// made `ago`, everything else in it being as the session last said.
    /// For tests, which have no subscription to report on. Returns false
    /// if there is no such session.
    pub fn report_limits(&mut self, session: SessionId, limits: Vec<Limit>, ago: Duration) -> bool {
        let Some(slot) = self.slot(session) else {
            return false;
        };
        let event = HookEvent {
            session,
            name: protocol::STATUS_EVENT.to_owned(),
            status: Some(StatusInfo {
                limits,
                ..slot.status.clone()
            }),
            ..Default::default()
        };
        let now = Instant::now();
        self.apply_hook_at(&event, now.checked_sub(ago).unwrap_or(now));
        true
    }

    /// One line per session describing its state, for diagnostics.
    pub fn describe(&self) -> Vec<String> {
        self.slots
            .iter()
            .map(|slot| {
                let id = slot.session.id;
                let shown = if Some(id) == self.active {
                    "active "
                } else if self.split && Some(id) == self.second {
                    "beside "
                } else if self.pops.has(id) {
                    "popped out "
                } else {
                    ""
                };
                let place = match self.stack.iter().position(|&s| s == id) {
                    Some(i) => format!("{shown}stack[{i}]"),
                    None => format!("{shown}stack[?]"),
                };
                let status = match slot.tracker.status() {
                    Status::Unknown => "unknown",
                    Status::Idle => "idle",
                    Status::Working => "working",
                    Status::Awaiting => "awaiting",
                };
                let grid = slot.session.grid();
                let launch = match &slot.launch {
                    Launch::Claude { args, .. } => format!("claude {}", args.join(" ")),
                    Launch::Shell { .. } => "shell".to_owned(),
                    Launch::Command { .. } => "command".to_owned(),
                    Launch::Remote { machine, dir, args, shell } => format!(
                        "remote {} {} {}{}",
                        machine.name,
                        dir,
                        if *shell { "shell" } else { "claude " },
                        args.join(" ")
                    ),
                };
                let cwd = slot.launch.cwd().map(|p| p.display().to_string()).unwrap_or_default();
                // What its label says in its title's place, while it does.
                let note = slot
                    .note
                    .as_ref()
                    .map(|note| format!(" note={:?}", note.text))
                    .unwrap_or_default();
                let unread = if slot.reading.shows() { " unread" } else { "" };
                format!(
                    "session {id}: {place} status={status} agents={} grid={}x{} kitty_keyboard={} title={:?} launch={:?} cwd={cwd:?}{note}{unread}",
                    slot.tracker.agents(),
                    grid.cols,
                    grid.rows,
                    slot.session.kitty_keyboard_flags(),
                    slot.session.title(),
                    launch.trim(),
                )
            })
            .chain(self.slots.iter().filter_map(|slot| {
                let (state, problem) = slot.session.link()?;
                // The sign of no connection: why it is up; how large and
                // where it is on the preview and on the window, in
                // points; and what is said under it on the window, if
                // that has been drawn.
                let s = self.scale;
                let at = |p: TileParams| {
                    format!("{:.0}@{:.0},{:.0}", p.size.x / s, p.center.x / s, p.center.y / s)
                };
                let sign = match slot.unlinked() {
                    None => "none".to_owned(),
                    Some(why) => {
                        let preview = self
                            .unlinked_mark_params(slot, slot.motion.pose())
                            .map(|p| format!(" on_preview={}", at(p)));
                        let window = slot
                            .pane
                            .as_ref()
                            .and_then(|pane| self.unlinked_pane_params(slot, pane.pose()))
                            .map(|pane| {
                                let note = pane.note.and(slot.unlinked_note());
                                format!(
                                    " on_window={}{}",
                                    at(pane.sign),
                                    note.map(|lines| format!(" note={:?}", lines.join(" / ")))
                                        .unwrap_or_default()
                                )
                            });
                        format!(
                            "{}{}{}",
                            match why {
                                Unlinked::Lost => "lost",
                                Unlinked::Unreached => "unreached",
                            },
                            preview.unwrap_or_default(),
                            window.unwrap_or_default(),
                        )
                    }
                };
                Some(format!(
                    "session {}: link={} mark={sign}{}",
                    slot.session.id,
                    match state {
                        LinkState::Connecting => "connecting",
                        LinkState::Connected => "connected",
                        LinkState::Reconnecting => "reconnecting",
                    },
                    problem.map(|p| format!(" problem={p:?}")).unwrap_or_default()
                ))
            }))
            .chain(self.slots.iter().map(|slot| {
                // How it is billed and what is said of that, whether
                // typing is held back from it, and how many things have
                // been; with where the button that lets typing through
                // is, in points, while that is on screen.
                let on = self.options.config.billing_guard;
                let billed = slot.billed();
                let how = match billed {
                    None => "unknown",
                    Some(Billed::Plan) => "plan",
                    Some(Billed::Credits) => "credits",
                    Some(Billed::Key) => "per token (API key)",
                    Some(Billed::Cloud) => "per token (cloud provider)",
                    Some(Billed::Unsure) => "per token, it seems",
                    Some(Billed::SignedOut) => "not signed in",
                };
                let guard = if slot.guarded(on) {
                    "typing held back"
                } else if slot.guard.accepted() {
                    "accepted"
                } else if billed.is_some_and(Billed::held) {
                    "off"
                } else {
                    "none"
                };
                // What a label says, if it is one that would be drawn now.
                let said = |label: Option<&Label>| match label.map(|l| &l.text) {
                    // (What it was drawn from: its lines, then its colour.)
                    Some(LabelKey::Tag(key)) => {
                        let lines: Vec<&str> = key.lines().collect();
                        lines[..lines.len().saturating_sub(1)].join(" / ")
                    }
                    _ => String::new(),
                };
                let banner = slot
                    .pane
                    .as_ref()
                    .and_then(|pane| self.billing_pane_params(slot, pane.pose()))
                    .map(|(_, label, _)| label);
                let band = self
                    .billing_mark_params(slot, slot.motion.pose())
                    .map(|(label, _)| label);
                let s = self.scale;
                let button = slot
                    .pane
                    .as_ref()
                    .and_then(|pane| self.guard_pane_params(slot, pane.pose()))
                    .map(|guard| {
                        let at = guard.button.center / s;
                        format!(" button={:.0},{:.0}", at.x, at.y)
                    });
                format!(
                    "session {}: billed={how:?} guard={guard:?} held_back={} banner={:?} preview={:?}{}",
                    slot.session.id,
                    slot.guard.held(),
                    said(banner),
                    said(band),
                    button.unwrap_or_default(),
                )
            }))
            .chain(self.headings.iter().enumerate().map(|(index, heading)| {
                let ids = |ids: &mut dyn Iterator<Item = SessionId>| {
                    ids.map(|id| id.to_string()).collect::<Vec<_>>().join(",")
                };
                match (&heading.key, &heading.text) {
                    (HeadingKey::Project(key), HeadingText::Project(name)) => {
                        let members = ids(&mut heading.sessions.iter().copied());
                        format!(
                            "project {index}: {}{name} [{}] sessions={members}",
                            key.machine
                                .as_ref()
                                .map(|m| format!("{}:", m.name))
                                .unwrap_or_default(),
                            key.dir,
                        )
                    }
                    (_, HeadingText::Machine { name, down, .. }) => {
                        let line = heading.line.as_ref();
                        format!(
                            "machine {index}: {name} link={} says={:?}+{:?}+{:?} sessions={}",
                            if *down { "down" } else { "up" },
                            line.map_or("", |line| line.chip.as_str()),
                            line.map_or("", |line| line.delay.as_str()),
                            line.map_or("", |line| line.count.as_str()),
                            ids(&mut heading.sessions.iter().copied()),
                        )
                    }
                    _ => String::new(),
                }
            }))
            .chain(std::iter::once(self.describe_stack()))
            .chain(self.updater.as_ref().and_then(Updater::label).map(|label| {
                format!(
                    "update:{label}{}",
                    if self.update_due() { "(due)" } else { "" }
                )
            }))
            .chain(self.pet.as_ref().map(|view| {
                let mut line = view.life.describe();
                if self.pet_place().is_none() {
                    line.push_str(" (no room: not drawn)");
                }
                line
            }))
            // What the pet says of the winter, while it snows.
            .chain(
                (self.pet.as_ref().filter(|_| self.snowing()))
                    .map(|view| view.life.describe_winter()),
            )
            // The snow, while it snows: the weather, and how many flakes.
            .chain(
                self.snowing()
                    .then(|| snow::describe(self.snow.clock(), self.sky())),
            )
            // The sleigh: where it is, when it is next due, or why it does
            // not fly.
            .chain(std::iter::once(self.santa.describe(
                Instant::now(),
                self.sleigh_wall(),
                self.santa_grounded(),
                self.viewport,
                self.scale,
            )))
            // What day it is, and what follows from it.
            .chain(std::iter::once(self.describe_season()))
            .chain(std::iter::once(self.describe_valentine()))
            .chain(self.describe_callers())
            .chain(std::iter::once(self.describe_day()))
            // The present: whether there is one, where, and what it is
            // doing; and how many frames so far have looked the window
            // over for it, which none does that has no present to place.
            .chain(std::iter::once(format!(
                "{} (window looked over {} times)",
                self.describe_presents(santa::present::Kind::Present),
                self.gift.surveys.get()
            )))
            // And the Christmas cookies, in the same words.
            .chain(std::iter::once(
                self.describe_presents(santa::present::Kind::Cookie),
            ))
            // And what is let go at Valentine's: only then, or while there is
            // one.
            .chain(
                self.presents_grounded()
                    .is_none()
                    .then(|| self.describe_presents(santa::present::Kind::Parcel))
                    .filter(|_| !self.season.winter()),
            )
            // The presents opened: what came out, and what it is doing; and the
            // cookies being eaten.
            .chain(std::iter::once(self.describe_unwrapping()))
            // The card on which one had for the first time is filled in.
            .chain(std::iter::once(self.describe_cards()))
            // The gifts and cookies that have been had (see
            // `settings::achievements`).
            .chain(std::iter::once(self.describe_achievements()))
            // What has settled, and the plow.
            .chain(self.describe_drift())
            // The string lights: where they hang and how each bulb looks.
            .chain(std::iter::once(self.lights_line()))
            .chain(std::iter::once(self.dock_hat_line()))
            .chain(std::iter::once(self.dock_arrow_line()))
            // The bird and the elf: where they are, or when one is due.
            .chain(std::iter::once(self.describe_perch()))
            // What crosses the bottom now and then.
            .chain(std::iter::once(self.describe_runners()))
            // The snowman in the corner: what there is of it, and where.
            .chain(std::iter::once(self.describe_snowman()))
            .chain(std::iter::once(self.describe_turns()))
            .chain(self.describe_usage())
            .chain(self.pointer_link().map(|link| {
                let cells: Vec<String> = link
                    .spans
                    .iter()
                    .map(|span| format!("{}:{}-{}", span.row, span.start, span.end))
                    .collect();
                let shown = if link.masked() {
                    format!(" shown as {:?}", link.shown)
                } else {
                    String::new()
                };
                format!("link: {}{shown} cells={}", link.target, cells.join(","))
            }))
            .chain(self.describe_find())
            // Whether frames are being drawn one after another, and if
            // not, how long after the last one the next is due.
            .chain(self.last_info.zip(self.last_frame).map(|(info, drawn)| {
                let wake = info.deadline.map_or("none".to_owned(), |at| {
                    format!("{}ms", at.saturating_duration_since(drawn).as_millis())
                });
                format!("frame: animating={} wake={wake}", info.animating)
            }))
            .chain(self.launcher.iter().flat_map(|panel| {
                std::iter::once("new-session panel: open".to_owned()).chain(panel.describe())
            }))
            .chain(self.prompts.is_some().then(|| "prompt picker: open".to_owned()))
            .chain(self.settings.is_some().then(|| "settings: open".to_owned()))
            .chain(self.describe_theme())
            .chain(self.browser.iter().flat_map(|panel| {
                std::iter::once("conversation browser: open".to_owned()).chain(panel.describe())
            }))
            .chain(self.fleet.iter().flat_map(|panel| {
                std::iter::once("machines view: open".to_owned()).chain(panel.describe())
            }))
            .chain(self.describe_changes())
            .chain(self.describe_session_options())
            .chain(self.describe_adopted())
            // The sessions in windows of their own.
            .chain(self.describe_popouts())
            .chain(self.describe_viewer())
            // The buttons of the preview under the pointer, and a close
            // button that waits for its second press.
            .chain(self.describe_preview_buttons())
            .chain(self.describe_armed())
            // What each preview says along its bottom edge.
            .chain(self.describe_badges())
            .collect()
    }

    /// Copy the active terminal's texture to the CPU (RGBA), for tests.
    pub fn read_active_texture(&self) -> Result<Option<(u32, u32, Vec<u8>)>> {
        let Some(slot) = self.active.and_then(|id| self.slot(id)) else {
            return Ok(None);
        };
        let data = crate::gpu::read_texture(&self.gpu, &slot.surface.texture)?;
        Ok(Some((slot.surface.width(), slot.surface.height(), data)))
    }
}
