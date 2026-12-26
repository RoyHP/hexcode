//! The headings in the side stack: the line over each project, with its
//! star, its name and the button for another session in it, and the one
//! over each other machine, with its rule and its button.
//!
//! What sessions are grouped by is here with them (`ProjectKey`: a folder
//! on a machine), and so are the favorites, which the star is for. Where
//! a machine's section begins, and how its line is laid out in cells, is
//! in `sections`; what a click on a heading does is in `mouse`.

use super::*;
use crate::config::{Change, Favorite};

/// The fewest cells a heading may be left with for a star to go before it.
const STARRED_HEADING_CELLS: f32 = 9.0;
/// The star of a project that is a favorite.
const STAR_GOLD: [u8; 3] = [0xf5, 0xc5, 0x42];

/// What sessions are grouped by in the side stack: a directory on a
/// machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectKey {
    pub(super) machine: Option<Machine>,
    /// As a person would write it, with `~` for home.
    pub(super) dir: String,
}

impl ProjectKey {
    /// The directory's own name, after `depth - 1` of the folders it is in.
    pub(super) fn name(&self, depth: usize) -> String {
        let dir = self.dir.trim_end_matches('/');
        let parts: Vec<&str> = dir
            .rsplit('/')
            .filter(|p| !p.is_empty())
            .take(depth)
            .collect();
        if parts.is_empty() {
            return "/".to_owned();
        }
        parts.into_iter().rev().collect::<Vec<_>>().join("/")
    }
}

/// What a heading in the stack says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum HeadingText {
    /// Over a project's sessions: its name. (Which machine it is on is
    /// said once, over that machine's projects.)
    Project(String),
    /// Over another machine's projects: its name, how many sessions it
    /// has in the stack, whether a connection to it is down, and how long a
    /// word takes there and back, in milliseconds, while that is known.
    /// `words`: the count is said in words where its line has room,
    /// which is when every machine's line has it (they say it alike).
    Machine {
        name: String,
        sessions: usize,
        down: bool,
        delay: Option<u32>,
        words: bool,
    },
}

/// What a heading in the stack is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum HeadingKey {
    Project(ProjectKey),
    /// Everything on another machine: see `sections`.
    Machine(Machine),
}

/// A heading in the stack. Over a project's sessions: a star that makes
/// the project a favorite, its name, which opens its past conversations,
/// and a button that starts another session in it. Over another machine's
/// projects: its name on a chip, a rule, how many sessions it has, and a
/// button that opens the new-session panel on that machine.
pub(super) struct Heading {
    pub(super) key: HeadingKey,
    pub(super) text: HeadingText,
    pub(super) label: Option<Label>,
    /// A project's star; a machine's rule.
    pub(super) star: TileGpu,
    pub(super) add: TileGpu,
    /// The sessions under it (a machine's chip tells of their
    /// connections), and how a machine's line is laid out, as last drawn.
    pub(super) sessions: Vec<SessionId>,
    pub(super) line: Option<sections::Line>,
    /// Where its left edge and its middle are, on their way to where they
    /// belong.
    pub(super) place: Motion,
}

impl Heading {
    /// Its left edge and its middle: where they are now or, for `settled`, where they are
    /// heading.
    fn at(&self, settled: bool) -> Vec2 {
        let pose = match settled {
            true => self.place.target(),
            false => self.place.pose(),
        };
        Vec2::new(pose.x, pose.y)
    }

    /// The project it is over, if it is a project's.
    pub(super) fn project(&self) -> Option<&ProjectKey> {
        match &self.key {
            HeadingKey::Project(project) => Some(project),
            HeadingKey::Machine(_) => None,
        }
    }

    /// The machine it is over, if it is a machine's.
    pub(super) fn machine(&self) -> Option<&Machine> {
        match &self.key {
            HeadingKey::Project(_) => None,
            HeadingKey::Machine(machine) => Some(machine),
        }
    }
}

/// How many cells at the end of a heading are kept clear for its button.
pub(super) const HEADING_BUTTON_CELLS: usize = 3;

/// The cells of a heading `cols` wide, of which a project's name has `room`.
pub(super) fn heading_cells(text: &HeadingText, cols: usize, room: usize) -> Vec<Cell> {
    use crate::session::char_cells;
    let name = match text {
        HeadingText::Project(name) => name,
        HeadingText::Machine {
            name,
            sessions,
            down,
            delay,
            words,
        } => {
            let line = sections::line(name, *sessions, *delay, cols, *words);
            return sections::cells(&line, *down);
        }
    };
    let mut cells = Vec::new();
    let mut put = |x: &mut usize, limit: usize, text: &str, fg, flags| {
        for c in text.chars() {
            let width = usize::from(char_cells(c));
            if *x + width > limit {
                return false;
            }
            if c != ' ' {
                cells.push(Cell {
                    x: *x as u16,
                    text: CellText::Char(c),
                    fg,
                    bg: None,
                    flags: if width == 2 {
                        flags | cell_flags::WIDE
                    } else {
                        flags
                    },
                    underline: UnderlineStyle::None,
                    underline_color: fg,
                });
            }
            *x += width;
        }
        true
    };
    let mut x = 0;
    // The name, and a mark that says there is more behind it. Short of
    // room, the mark goes first; then the name is cut, with an ellipsis.
    const MORE: &str = " ▾";
    let wide: usize = name.chars().map(|c| usize::from(char_cells(c))).sum();
    if wide + MORE.chars().count() <= room {
        put(&mut x, room, name, LABEL_COLOR, cell_flags::BOLD);
        put(&mut x, room, MORE, TITLE_COLOR, 0);
    } else if wide <= room {
        put(&mut x, room, name, LABEL_COLOR, cell_flags::BOLD);
    } else {
        put(
            &mut x,
            room.saturating_sub(1),
            name,
            LABEL_COLOR,
            cell_flags::BOLD,
        );
        put(&mut x, room, "…", LABEL_COLOR, 0);
    }
    cells
}

impl Workspace {
    /// Whether the connection of any of these sessions is down (see
    /// `sections::is_down`).
    pub(super) fn any_down(&self, sessions: &[SessionId]) -> bool {
        sections::is_down(sessions.iter().map(|&id| self.slot(id)?.unlinked()))
    }

    /// How long a word takes to the machine these sessions are on and back, as
    /// far as any of them can tell. (They are on one connection, and say the
    /// same; of any that have one of their own, the longest.) While a connection
    /// is down nothing is said of it.
    pub(super) fn delay_of(&self, sessions: &[SessionId]) -> Option<u32> {
        if self.any_down(sessions) {
            return None;
        }
        let slots = sessions.iter().filter_map(|&id| self.slot(id));
        slots.filter_map(|slot| slot.session.delay()).max()
    }

    /// Whether any machine's line says something else of that than there is to
    /// say now.
    pub(super) fn delays_changed(&self) -> bool {
        self.headings.iter().any(|heading| match &heading.text {
            HeadingText::Machine { delay, .. } => *delay != self.delay_of(&heading.sessions),
            HeadingText::Project(_) => false,
        })
    }

    /// How many cells a machine's line has: it has no star before it,
    /// and the whole width of the column.
    pub(super) fn machine_cols(&self) -> usize {
        let cell = self.term.cell_metrics().width as f32 * self.layout.heading_scale;
        (self.layout.preview_w / cell.max(1.0))
            .floor()
            .clamp(4.0, 200.0) as usize
    }

    /// The project a session is grouped under in the stack: its own, by
    /// the one name its folder goes by (see `spelling`), on its machine as
    /// that is listed now (see `sections::settled`).
    pub(super) fn project_of(&self, slot: &Slot) -> ProjectKey {
        sections::settled(self.spelled(slot), &self.listed)
    }

    /// Where a heading goes: where it is now or, for `settled`, where it
    /// is heading. A machine's starts at the column's edge, having no
    /// star before it, and is as bright as the chips on the previews.
    pub(super) fn heading_params(
        &self,
        index: usize,
        settled: bool,
    ) -> Option<(&Label, TileParams)> {
        let heading = self.headings.get(index)?;
        let label = heading.label.as_ref()?;
        let l = &self.layout;
        let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * l.heading_scale;
        let at = heading.at(settled);
        let machine = heading.machine().is_some();
        let inset = self.heading_inset(index);
        let center = Vec2::new(at.x + inset + size.x / 2.0, at.y)
            .round()
            .extend(0.0);
        let pointed = self.hover == Hover::Heading(index)
            || self.is_half(index) && self.points_at_heading(index);
        Some((
            label,
            TileParams {
                dim: if pointed || machine { 0.0 } else { 0.18 },
                ..TileParams::plain(center, size)
            },
        ))
    }

    /// The thin rule across a machine's heading, from its chip to what is
    /// said at its end, in the chip's colour. None where there is
    /// no room for one that would be seen.
    pub(super) fn heading_rule_params(&self, index: usize) -> Option<TileParams> {
        let heading = self.headings.get(index)?;
        let HeadingText::Machine { down, .. } = heading.text else {
            return None;
        };
        let line = heading.line.as_ref()?;
        let l = &self.layout;
        let cell = self.term.cell_metrics().width as f32 * l.heading_scale;
        // (With little between the two, it keeps less clear of them, so
        // that there is still something of it.)
        let between = line.said_at().saturating_sub(line.chip_cells());
        let gap = (cell * if between < 3 { 0.5 } else { 0.8 }).round();
        let left = (l.preview_left + line.chip_cells() as f32 * cell + gap).round();
        let right = (l.preview_left + line.said_at() as f32 * cell - gap).round();
        if right - left < cell * 0.75 {
            return None;
        }
        let [r, g, b] = sections::color(down).map(|c| f32::from(c) / 255.0);
        // (On whole pixels, both ways: it is a pixel or two thick, at
        // the middle of the line as the heading itself is placed.)
        let thick = self.scale.max(1.0).round();
        let y = heading.place.pose().y.round() + (thick % 2.0) / 2.0;
        Some(TileParams {
            icon: Icon::Blank,
            fill: [r, g, b, 0.45],
            ..TileParams::plain(
                Vec3::new((left + right) / 2.0, y, 0.0),
                Vec2::new(right - left, thick),
            )
        })
    }

    /// Whether a heading has half of the column: two projects share its row.
    /// There is hardly more room there than for the name. So that has all of it, and
    /// the star and the button are at its end only while it is pointed at.
    pub(super) fn is_half(&self, index: usize) -> bool {
        (self.rows.spans.get(index)).is_some_and(|(_, width)| *width < self.layout.preview_w)
    }

    fn points_at_heading(&self, index: usize) -> bool {
        [
            Hover::Heading(index),
            Hover::HeadingStar(index),
            Hover::HeadingAdd(index),
        ]
        .contains(&self.hover)
    }

    /// Whether a project's heading has its star before the name: in a column too
    /// narrow for both (a very large font), the name matters more.
    fn star_leads(&self, index: usize) -> bool {
        let inset = (self.layout.heading_h * 1.1).round();
        let cell = self.heading_cell();
        let fits = cell > 0.0 && (self.layout.preview_w - inset) / cell >= STARRED_HEADING_CELLS;
        let project = self.headings.get(index).and_then(Heading::project);
        fits && project.is_some() && !self.is_half(index)
    }

    /// The width of one cell of a heading.
    pub(super) fn heading_cell(&self) -> f32 {
        self.term.cell_metrics().width as f32 * self.layout.heading_scale
    }

    /// How far a heading's name is set in, to leave room for its star.
    pub(super) fn heading_inset(&self, index: usize) -> f32 {
        match self.star_leads(index) {
            true => (self.layout.heading_h * 1.1).round(),
            false => 0.0,
        }
    }

    /// How many cells a project's heading is wide, and how many of them its name has.
    pub(super) fn heading_room(&self, index: usize) -> (u16, usize) {
        let l = &self.layout;
        let width = self
            .rows
            .spans
            .get(index)
            .map_or(l.preview_w, |span| span.1);
        let cells = ((width - self.heading_inset(index)) / self.heading_cell()).floor();
        let cols = cells.clamp(1.0, 200.0) as u16;
        let buttons = match self.is_half(index) {
            false => HEADING_BUTTON_CELLS,
            true if !self.points_at_heading(index) => 0,
            true => {
                let star = self.heading_star_params(index, true);
                let first = star.or(self.heading_add_params(index, true));
                let end = self.rows.spans[index].0 + width;
                let from = first.map_or(end, |first| first.center.x - first.size.x / 2.0);
                ((end - from) / self.heading_cell() + 0.3).ceil() as usize
            }
        };
        (cols, usize::from(cols).saturating_sub(buttons))
    }

    /// Whether the buttons of a heading are to be seen now: where it has half of the
    /// column, while it is pointed at.
    pub(super) fn shows_heading_buttons(&self, index: usize) -> bool {
        !self.is_half(index) || self.points_at_heading(index)
    }

    /// A project as a favorite, if it can be one: it is in a folder with a
    /// whole path, on this Mac or on a machine that is saved. A machine is
    /// known by where it is as well as by its name, so that a session
    /// opened before its machine was renamed still belongs to it (as the
    /// stack has it: `Machine::listed_at`).
    pub(super) fn favorite_of(&self, project: &ProjectKey) -> Option<Favorite> {
        let machines = &self.options.config.machines;
        let machine = match &project.machine {
            None => None,
            Some(machine) => Some(machines[machine.listed_at(machines)?].name.as_str()),
        };
        let favorite = Favorite::new(machine, &project.dir);
        favorite.problem().is_none().then_some(favorite)
    }

    /// The star before a project's heading: an outline, filled in gold
    /// once the project is a favorite.
    pub(super) fn heading_star_params(&self, index: usize, settled: bool) -> Option<TileParams> {
        let heading = self.headings.get(index)?;
        // No star where there is no room for one, or nothing it could do.
        let chosen = self.is_starred(heading.project()?)?;
        let side = self.layout.heading_h;
        let at = heading.at(settled);
        let x = if self.star_leads(index) {
            at.x + side / 2.0
        } else if self.is_half(index)
            && self.layout.pair_w - side * 2.3 >= 3.0 * self.heading_cell()
        {
            // (Beside the other button.)
            at.x + self.layout.pair_w - side * 1.8
        } else {
            return None;
        };
        let center = Vec2::new(x, at.y).round();
        let pointed = self.hover == Hover::HeadingStar(index);
        let [r, g, b] = STAR_GOLD.map(|c| f32::from(c) / 255.0);
        let (icon, fill) = match (chosen, pointed) {
            (true, true) => (Icon::StarFilled, [1.0, 0.88, 0.45, 1.0]),
            (true, false) => (Icon::StarFilled, [r, g, b, 1.0]),
            (false, true) => (Icon::Star, [r, g, b, 1.0]),
            (false, false) => (Icon::Star, [1.0, 1.0, 1.0, 0.34]),
        };
        Some(TileParams {
            icon,
            fill,
            ..TileParams::plain(center.extend(0.0), Vec2::splat(side))
        })
    }

    /// Make a project a favorite, or no longer one. The file is changed as
    /// it is on disk now.
    pub(super) fn toggle_favorite(&mut self, index: usize) {
        let project = self.headings.get(index).and_then(Heading::project);
        let Some(project) = project.cloned() else {
            return;
        };
        let _ = self.reload_config();
        let Some(now) = self.favorite_of(&project).map(Favorite::settled) else {
            return;
        };
        // (Taken away as it was saved, in whichever way it was written; and
        // every one of them, if it was saved in several. Of those that may
        // be another folder after all, one at a time.)
        let like = self.favorites_like(project.machine.as_ref(), &now);
        let sure = like.iter().filter(|(_, sure)| *sure).count();
        let gone = like.into_iter().filter(|(_, known)| *known || sure == 0);
        let was: Vec<Favorite> = gone.take(sure.max(1)).map(|(one, _)| one).collect();
        let changes: Vec<Change> = if was.is_empty() {
            vec![Change::Favorite {
                was: None,
                now: Some(now),
            }]
        } else {
            let gone = |was| Change::Favorite {
                was: Some(was),
                now: None,
            };
            was.into_iter().map(gone).collect()
        };
        let saved = match self.options.config_path.clone() {
            Some(path) => (changes.iter()).try_for_each(|change| Config::save(&path, change)),
            None => Ok(()),
        };
        match saved {
            Ok(()) => {
                // What the file says now, or failing that what was asked.
                if self.options.config_path.is_none() || self.reload_config().is_some() {
                    for change in &changes {
                        self.options.config.apply(change);
                    }
                }
            }
            // The settings panel is where a file that cannot be changed
            // is shown and put right.
            Err(e) => {
                let problem = format!("{e:#}");
                self.open_settings();
                if let Some(panel) = &mut self.settings {
                    panel.set_note(if problem.starts_with("not saved") {
                        problem
                    } else {
                        format!("not saved: {problem}")
                    });
                }
            }
        }
    }

    /// The button at the end of a heading: another session in that
    /// project, or the new-session panel on that machine. A machine that
    /// is not listed any more has none: the panel could not be opened on
    /// it. Nor has a line with room for nothing but some of the name.
    pub(super) fn heading_add_params(&self, index: usize, settled: bool) -> Option<TileParams> {
        let heading = self.headings.get(index)?;
        if heading
            .machine()
            .is_some_and(|machine| !sections::has_button(machine, &self.listed))
            || heading.line.as_ref().is_some_and(|line| !line.button)
        {
            return None;
        }
        let l = &self.layout;
        let side = l.heading_h;
        let at = heading.at(settled);
        let width = self
            .rows
            .spans
            .get(index)
            .map_or(l.preview_w, |span| span.1);
        // (On its way from the right half to a row of its own it stays in the column.)
        let end = (at.x + width).min(l.preview_left + l.preview_w);
        let center = Vec2::new(end - side / 2.0, at.y).round();
        let pointed = self.hover == Hover::HeadingAdd(index);
        Some(TileParams {
            radius: 3.0 * self.scale,
            border_color: [1.0, 1.0, 1.0, if pointed { 0.4 } else { 0.18 }],
            border_width: self.scale.max(1.0),
            icon: Icon::Plus,
            fill: [1.0, 1.0, 1.0, if pointed { 0.2 } else { 0.05 }],
            ..TileParams::plain(center.extend(0.0), Vec2::splat(side))
        })
    }
}
