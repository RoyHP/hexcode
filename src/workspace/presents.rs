//! The presents the sleigh lets go, as the window keeps and draws them:
//! where one can come to rest, its picture, and the click that opens it
//! (how one falls and lies is in `santa::present`, and what comes out of
//! it in `unwrapping`). The Christmas cookies it lets go are among them, and
//! are kept and drawn by the same means (see `santa::cookie`).
//!
//! Where a present can lie is worked out from the tiles of the frame
//! itself (`Found`): on the top edge of a window or at the bottom, in front
//! of nearly all there is, and not over a few things as it is let go (see
//! `santa::present::Ground`). That is work, and only a frame with a present
//! to place does it. What is written in the sessions, which one that floats
//! keeps clear of where it can, is looked at only when one leaves the sleigh
//! (`Workspace::about_to_land`). The visitors that need to know what stands in the
//! window ask for the same (`window_ground`), and keep clear of all of it.

use super::*;
use crate::santa::{cookie, present::Kind};

/// The presents the sleigh lets go, and what they are drawn with.
#[derive(Default)]
pub(super) struct PresentView {
    pub(super) present: santa::present::Present,
    /// A picture for each present there is (by which it is: see
    /// `Look::of`): a tile, and which present and what of it is in the
    /// tile's texture now. There is none while there is no present.
    pictures: Vec<PresentPicture>,
    /// And one of its shadow for each that floats, with how wide the shadow
    /// in it is now.
    shadows: Vec<ShadowPicture>,
    /// The window as the last frame drawn had it: where a present can
    /// rest, and what it must keep clear of.
    pub(super) ground: santa::present::Ground,
    /// The presents as the last frame drew them, which is what a click
    /// is on: none that was not drawn.
    pub(super) look: Vec<santa::present::Look>,
    /// When the sleigh last gave a present, and where it was clicked for
    /// that, if it was (see `press_on_santa`).
    gave: Option<(Instant, Option<Vec2>)>,
    /// Where the one last opened by a click lay, and when it was clicked
    /// (see `present_press`).
    opened: Option<(santa::present::Block, Instant)>,
    /// For tests: a step is about to ask for a present, and the next
    /// frame is to look the window over for it (see `present_surveyed`).
    pub(super) survey: bool,
    /// How many frames have looked the window over, for diagnostics: it
    /// is work that only frames with a present to place should do.
    pub(super) surveys: std::cell::Cell<u64>,
    /// Whether the snow falls, and has moved in this frame (see
    /// `Present::snowed`).
    pub(super) flakes: Option<bool>,
    /// The line being typed at in each session that is up.
    lines: Vec<Line>,
    /// Since when each present that lies there has been where it is.
    stands: Vec<Stands>,
    /// The presents opened, and the gifts out of them.
    pub(super) unwrapping: unwrapping::Unwrapping,
}

/// For how long after the sleigh has given its present a click on it is
/// still taken for one meant for it; and how far from the first of a double
/// click on it the second may be, in points.
const JUST_GAVE: Duration = Duration::from_secs(1);
const SAME_SPOT: f32 = 12.0;

/// How long a present has to have been where it is before a click there is
/// its own: one just before that was meant for what it has come down on.
pub(super) const ITS_OWN: Duration = Duration::from_millis(300);

/// Where a present at rest was drawn, and since when it has been there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stands {
    of: u64,
    at: (f32, f32),
    since: Instant,
}

/// Since when each present drawn has been where it is, given how that was
/// at the frame before: from now for one that has just come to rest, come
/// into sight or made way for another in a smaller window. (Not for one that goes up a little with
/// the snow it lies on, which it does a pixel at a time.)
fn standing(before: &[Stands], looks: &[santa::present::Look], now: Instant) -> Vec<Stands> {
    let at_rest = looks.iter().filter(|look| !look.over);
    at_rest
        .map(|look| {
            let (at, far) = ((look.x, look.y), (4 * look.pixel) as f32);
            let there = before.iter().find(|stood| {
                let off = (stood.at.0 - at.0).abs().max((stood.at.1 - at.1).abs());
                stood.of == look.of && off < far
            });
            Stands {
                of: look.of,
                at,
                since: there.map_or(now, |stood| stood.since),
            }
        })
        .collect()
}

/// How long the cursor has to have been in a row for that to be the line
/// being typed at.
const SETTLES: Duration = Duration::from_millis(400);

/// The line being typed at in a session, by where its cursor is: the row
/// that has been in for a while. A program that prints has it here and
/// there from one frame to the next, and a present that is let go is to keep
/// off the line it will be in, not one of those.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    session: SessionId,
    /// The row the cursor is in, if it is in sight, and since when.
    row: Option<u16>,
    since: Instant,
    settled: Option<u16>,
}

impl Line {
    fn new(session: SessionId, row: Option<u16>, now: Instant) -> Line {
        Line {
            session,
            row,
            since: now,
            settled: row,
        }
    }

    /// The cursor is in that row now.
    fn seen(&mut self, row: Option<u16>, now: Instant) {
        if row != self.row {
            (self.row, self.since) = (row, now);
        }
        if now.saturating_duration_since(self.since) >= SETTLES {
            self.settled = row;
        }
    }
}

/// Which present is in the texture, and what of it, in what pose.
type PresentDrawn = (usize, santa::present::Shown, santa::present::Pose);

/// One present's picture: which present it is for, its tile, its texture,
/// and what is in that now.
type PresentPicture = (
    u64,
    TileGpu,
    wgpu::Texture,
    std::cell::Cell<Option<PresentDrawn>>,
);

/// One shadow's picture: which present it is under, its tile, its texture,
/// and how wide the shadow in that is.
type ShadowPicture = (u64, TileGpu, wgpu::Texture, std::cell::Cell<Option<usize>>);

/// Where the tile of a shadow goes, under a present with pixels of that
/// size.
pub(super) fn shadow_params(shadow: &santa::present::Shadow, pixel: u32) -> TileParams {
    let size = Vec2::from(santa::present::Shadow::size(pixel));
    let center = Vec2::from(shadow.at) + Vec2::new(0.0, size.y / 2.0);
    TileParams {
        opacity: shadow.opacity,
        ..TileParams::plain(center.round().extend(0.0), size)
    }
}

/// The parts of a session's title above its window that are written in,
/// given all that its tile takes up. (The tile is as wide as the window
/// has room for, and most of it is empty: the name and title at its left,
/// and what is said of the model and the cost at its right.)
fn written_in(
    text: &LabelText,
    cols: usize,
    within: santa::present::Block,
) -> Vec<santa::present::Block> {
    let cols = cols.max(1);
    let cell = (within.to.0 - within.from.0) / cols as f32;
    let mut cells: Vec<(usize, usize)> = label_rows(text, cols, false)
        .iter()
        .flatten()
        .map(|cell| {
            let wide = usize::from(cell.flags & cell_flags::WIDE != 0);
            (usize::from(cell.x), usize::from(cell.x) + 1 + wide)
        })
        .collect();
    cells.sort_unstable();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (from, to) in cells {
        match runs.last_mut() {
            Some(run) if from <= run.1 => run.1 = run.1.max(to),
            _ => runs.push((from, to)),
        }
    }
    runs.into_iter()
        .map(|(from, to)| santa::present::Block {
            from: (within.from.0 + from as f32 * cell, within.from.1),
            to: (within.from.0 + to as f32 * cell, within.to.1),
        })
        .collect()
}

/// How much of a row of text, at its top and at its foot, has next to
/// nothing in it, in points: a present that reaches no further into the
/// row is not over what is written there.
const SPARE: f32 = 1.5;

/// What a tile a frame draws in the window is to a present.
enum Stood<'a> {
    /// A session's title above its window: what it says, and how many
    /// cells across its tile is. Only what is written counts: the rest of
    /// the tile is empty.
    Title(&'a LabelText, usize),
    /// The tag under the focused window.
    Under,
    /// A session's window.
    Window,
    /// What is open over a session's window, to be read or typed in there
    /// and then: the bar to find something with, what a dictation has
    /// heard, what holds typing back. A present does not come to rest there,
    /// and it is drawn over one that lies where it opens.
    Open,
    /// Anything else, which is read or clicked: a preview, a button, a tag.
    Other,
}

/// A session's window that is up: its tile, the place at its top-right
/// corner that visitors keep clear of, by its middle and reach (a close
/// button used to appear there when the pointer came near; it is gone, and
/// its room is kept: nothing in the window has moved for its going), and
/// the part of what is written in it that a present does not come to rest
/// over (see
/// `Workspace::attended`).
struct WindowUp {
    session: SessionId,
    window: TileParams,
    corner: (Vec2, f32),
    attended: Option<santa::present::Block>,
}

/// The window as a frame draws it, for whoever is to come to rest in it:
/// the edges there are (the top edges of the session windows that are up
/// and the bottom edge of the app's window), and all that is drawn, told
/// for what it is. Presents and visitors make different things of it.
struct Found {
    viewport: (u32, u32),
    scale: f32,
    top_inset: f32,
    ledges: Vec<santa::present::Ledge>,
    /// What is read or clicked, and of that what is open over a window.
    stands: Vec<santa::present::Block>,
    open: Vec<santa::present::Block>,
    under: Vec<santa::present::Block>,
    windows: Vec<santa::present::Block>,
    corners: Vec<santa::present::Block>,
    attended: Vec<santa::present::Block>,
    sessions: Vec<SessionId>,
}

impl Found {
    /// The window, given the tiles a frame draws in it, each told for what
    /// it is, and the sessions' windows that are up.
    fn new<'a>(
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
        tiles: impl IntoIterator<Item = (Stood<'a>, TileParams)>,
        up: &[WindowUp],
        sessions: Vec<SessionId>,
    ) -> Found {
        use santa::present::{Block, Home, Ledge};
        let (width, height) = (viewport.0 as f32, viewport.1 as f32);
        let mut found = Found {
            viewport,
            scale,
            top_inset,
            ledges: Vec::new(),
            stands: Vec::new(),
            open: Vec::new(),
            under: Vec::new(),
            windows: Vec::new(),
            corners: Vec::new(),
            attended: Vec::new(),
            sessions,
        };
        for (stood, p) in tiles {
            let Some(block) = tile_block(viewport, &p) else {
                continue;
            };
            match stood {
                Stood::Title(text, cols) => found.stands.extend(written_in(text, cols, block)),
                Stood::Under => found.under.push(block),
                Stood::Window => found.windows.push(block),
                Stood::Open => found.open.push(block),
                Stood::Other => found.stands.push(block),
            }
        }
        for WindowUp {
            session,
            window,
            corner: (kept, reach),
            attended,
        } in up
        {
            let [corner, opposite, ..] = Scene::corners(viewport, window);
            found.ledges.push(Ledge {
                home: Home::Window(*session),
                y: corner.y.min(opposite.y),
                from: corner.x.min(opposite.x) + window.radius,
                to: corner.x.max(opposite.x) - window.radius,
            });
            found.corners.push(Block {
                from: (*kept - *reach).into(),
                to: (*kept + *reach).into(),
            });
            found.attended.extend(attended);
        }
        // (The corners of the app's own window are round.)
        let corner = 10.0 * scale;
        found.ledges.push(Ledge {
            home: Home::Floor,
            y: height,
            from: corner,
            to: width - corner,
        });
        found
    }

    /// The part of the window along its top that is so high and wide, if
    /// it has a title bar.
    fn bar(&self, wide: f32, high: f32) -> Option<santa::present::Block> {
        (self.top_inset > 0.0).then_some(santa::present::Block {
            from: (0.0, 0.0),
            to: (wide, high),
        })
    }

    /// As a visitor finds it, who is not to be clicked away: it keeps clear
    /// of every tile there is, of the title bar, which is the system's to
    /// move the window by, and of the place kept at each window's corner.
    /// The tag under the focused window is told apart.
    fn for_visitors(self) -> santa::present::Ground {
        let bar = self.bar(self.viewport.0 as f32, self.top_inset);
        let taken = (bar.into_iter())
            .chain(self.windows)
            .chain(self.stands)
            .chain(self.open)
            .chain(self.corners);
        santa::present::Ground {
            ledges: self.ledges,
            taken: taken.collect(),
            lain_on: self.under,
            sessions: self.sessions,
            ..Default::default()
        }
    }

    /// As a present finds it, whose windows have an empty border so wide:
    /// it is never over the window's own buttons, and does not come to rest over
    /// what is open over a
    /// session's window or over what is attended to in one (the line being
    /// typed at, a question) as it is let go; and
    /// it may lie over all else, the title bar and what is written in the
    /// windows among it.
    fn for_presents(self, border: f32) -> santa::present::Ground {
        let buttons = self.bar(
            WINDOW_BUTTONS.x * self.scale,
            self.top_inset.max(WINDOW_BUTTONS.y * self.scale),
        );
        let written = self.windows.iter().map(|window| santa::present::Block {
            from: (window.from.0 + border, window.from.1 + border),
            to: (window.to.0 - border, window.to.1 - border),
        });
        let written_to = (written.clone()).fold(0.0, |lowest: f32, block| lowest.max(block.to.1));
        santa::present::Ground {
            ledges: self.ledges,
            lain_on: self.stands.into_iter().chain(self.under).collect(),
            written: written.collect(),
            words: Vec::new(),
            view: (self.viewport.0 as f32, self.viewport.1 as f32),
            taken: buttons.into_iter().collect(),
            passing: self.open.into_iter().chain(self.attended).collect(),
            sessions: self.sessions,
            sinks: border,
            written_to,
        }
    }
}

/// Where a tile is drawn in the window: of one cut off at the edge of a
/// scrolled stack, the part that is drawn; of one that cannot be seen,
/// nothing.
pub(super) fn tile_block(viewport: (u32, u32), p: &TileParams) -> Option<santa::present::Block> {
    let corners = Scene::corners(viewport, p);
    let from = corners.iter().fold(Vec2::MAX, |least, at| least.min(*at));
    let to = corners.iter().fold(Vec2::MIN, |most, at| most.max(*at));
    let (first, last) = p.clip.unwrap_or((f32::MIN, f32::MAX));
    let (top, bottom) = (from.y.max(first), to.y.min(last));
    (p.opacity > 0.01 && bottom > top && to.x > from.x).then_some(santa::present::Block {
        from: (from.x, top),
        to: (to.x, bottom),
    })
}

/// Whether a frame is to look the window over for where a present can be
/// (`present_survey`): only one that has a present to place, in the air,
/// at rest or opening, or a flight under way with one still to give; or a card
/// beside what came out of one (see `collected`);
/// or, in a test, one a step asked to. On every other frame of the winter
/// nothing of the kind is worked out.
fn present_surveyed(lies: bool, carried: bool, asked: bool) -> bool {
    lies || carried || asked
}

/// Whether a point is on the present, given the present as the last
/// frame drew it: anywhere a present at rest is drawn, whatever lies
/// under it there (at the bottom it may have come down on the tag under
/// a window). One in the air or opening is not there to be pointed at.
fn press_is_the_presents(look: Option<santa::present::Look>, point: Vec2) -> bool {
    look.is_some_and(|look| look.holds(point.into()))
}

/// Whose a press of a mouse button is, as far as the present goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PresentPress {
    /// The present's, and it opens: the left button on one at rest.
    Opens,
    /// The present's, and nothing comes of it: another button on one at
    /// rest, or any button where one has only just been opened.
    Kept,
    /// Not the present's: it goes to whatever is there, as ever.
    Passes,
}

/// Whose a press at a point is: `look` is the present as the last frame
/// drew it, `opened` where the one last opened lay and when, `panel`
/// whether a panel is open over the window, `left` whether it is the left
/// button.
///
/// A panel and its backdrop are in front of a present at rest, and a
/// press with one open is the panel's. Otherwise a press anywhere on a
/// present at rest is the present's and nothing else's, whatever is under
/// it: no button is clicked, no session is given the focus, nothing is
/// selected. The left button opens it; the others do nothing. And for as
/// long as a double click takes after it opened, a press where it lay is
/// kept too: that is the second click of a double click on the present,
/// not a click on what it was lying on.
fn present_press(
    look: Option<santa::present::Look>,
    opened: Option<(santa::present::Block, Instant)>,
    panel: bool,
    left: bool,
    point: Vec2,
    now: Instant,
) -> PresentPress {
    if panel {
        return PresentPress::Passes;
    }
    if press_is_the_presents(look, point) {
        return if left {
            PresentPress::Opens
        } else {
            PresentPress::Kept
        };
    }
    let hasty = opened.is_some_and(|(lay, at)| {
        now.saturating_duration_since(at) < links::DOUBLE_CLICK
            && (lay.from.0..lay.to.0).contains(&point.x)
            && (lay.from.1..lay.to.1).contains(&point.y)
    });
    if hasty {
        PresentPress::Kept
    } else {
        PresentPress::Passes
    }
}

/// A number given to one of the `present:` steps of a test: it has to be
/// one (not NaN, not endless) and within what the step can take.
fn present_number(what: &str, text: &str, from: f32, to: f32) -> Result<f32> {
    let number: f32 = text
        .parse()
        .map_err(|_| anyhow::anyhow!("present: {what} must be a number, not {text:?}"))?;
    if !(number >= from && number <= to) {
        anyhow::bail!("present: {what} must be from {from} to {to}, not {text:?}");
    }
    Ok(number)
}

/// Where something is written in a session's window whose top-left corner is
/// there, as its screen is now: each stretch of words, in physical pixels.
fn words_in(slot: &Slot, corner: Vec2) -> impl Iterator<Item = santa::present::Block> {
    let grid = slot.session.grid();
    let from = corner + Vec2::new(grid.pad as f32, (grid.pad + grid.top) as f32);
    let cell = Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
    let words = slot.session.words().into_iter();
    words.map(move |(row, first, after)| {
        let at = |x: u16, y: u16| (from + cell * Vec2::new(f32::from(x), f32::from(y))).into();
        santa::present::Block {
            from: at(first, row),
            to: at(after, row + 1),
        }
    })
}

impl Workspace {
    // ---- the present the sleigh lets go --------------------------------

    /// How large each of a present's pixels is, and none where the sleigh
    /// cannot fly.
    pub(super) fn present_pixel(&self) -> Option<u32> {
        self.presents_grounded()
            .is_none()
            .then(|| santa::present::pixel(self.scale))
    }

    /// The window as a present finds it, given the tiles this frame draws
    /// in it.
    fn present_survey(&self, tiles: &[(&TileGpu, TileParams)]) -> santa::present::Ground {
        self.gift.surveys.set(self.gift.surveys.get() + 1);
        // (And the snowman's corner, or the flower box, which one comes down
        // clear of.)
        self.found(tiles)
            .for_presents(self.layout.grid.pad as f32 + SPARE * self.scale)
            .clear_of(self.snowman_block().into_iter().chain(self.planter_block()))
    }

    /// The window as a visitor finds it (see `visits`).
    pub(super) fn window_ground(&self, tiles: &[(&TileGpu, TileParams)]) -> santa::present::Ground {
        self.found(tiles).for_visitors()
    }

    /// The part of what is written in a session's window that is up which a
    /// present does not come to rest over, nor a gift: while Claude is asking a question there, all
    /// of it (the question may be anywhere in it); otherwise the line being
    /// typed at, all across, if that is in sight.
    fn attended(&self, slot: &Slot, window: &TileParams) -> Option<santa::present::Block> {
        let Vec2 { x: wide, y: high } = window.size;
        let left = window.center.x - wide / 2.0;
        let top = window.center.y - high / 2.0;
        let grid = slot.session.grid();
        let pad = grid.pad as f32;
        let (from, to) = if slot.tracker.asking() {
            (top + pad, top + high - pad)
        } else {
            let mut lines = self.gift.lines.iter();
            let row = lines
                .find(|line| line.session == slot.session.id)?
                .settled?;
            let cell = grid.cell_h as f32;
            let from = top + pad + grid.top as f32 + f32::from(row) * cell;
            (from, from + cell)
        };
        let spare = SPARE * self.scale;
        Some(santa::present::Block {
            from: (left, from + spare),
            to: (left + wide, to - spare),
        })
    }

    /// The window as one leaving the sleigh now finds it: as the last frame
    /// had it, clear of a bird that sits there, of the gifts that are out and of
    /// the cards beside those had for the first time,
    /// as of all else, and with the words there are in the sessions that are
    /// up, for one that floats. (A cookie that is being eaten is in the way of
    /// another cookie, and not of a present.)
    pub(super) fn about_to_land(&self, kind: Kind, now: Instant) -> santa::present::Ground {
        let eaten = match kind {
            Kind::Present | Kind::Parcel => Vec::new(),
            Kind::Cookie => self.cookies_eaten(),
        };
        let cards = self.gift.unwrapping.cards.iter().map(|card| card.stretch());
        let gifts = self.gifts_rest().into_iter().chain(eaten).flatten();
        let gifts = gifts.chain(cards);
        let gifts = gifts.map(|(from, to)| santa::present::Block {
            from: from.into(),
            to: to.into(),
        });
        let sits = self.perches.sits(now, self.scale);
        let mut ground = (self.gift.ground).clear_of(sits.into_iter().chain(gifts));
        ground.passing.extend(self.callers_sit());
        let up = [self.active, self.second.filter(|_| self.split)];
        for slot in up.into_iter().flatten().filter_map(|id| self.slot(id)) {
            let Some(pose) = self.shown_pose(slot) else {
                continue;
            };
            let window = self.tile_params(slot, pose, true);
            let corner = window.center.truncate() - window.size / 2.0;
            ground.words.extend(words_in(slot, corner));
        }
        ground
    }

    /// Where the presents and cookies are, or are to come to rest, with the room
    /// each keeps.
    pub(super) fn presents_rooms(&self) -> Vec<santa::present::Block> {
        let pixel = self.present_pixel();
        pixel.map_or_else(Vec::new, |pixel| {
            self.gift.present.rooms(&self.gift.ground, pixel)
        })
    }

    /// See where the cursor is in the sessions that are up, for the line
    /// being typed at in each (see `Line`).
    fn follow_lines(&mut self, now: Instant) {
        let up = [self.active, self.second.filter(|_| self.split)];
        let rows: Vec<(SessionId, Option<u16>)> = (up.into_iter().flatten())
            .filter_map(|id| self.slot(id))
            .map(|slot| (slot.session.id, slot.session.ime_cell().map(|cell| cell.1)))
            .collect();
        let lines = &mut self.gift.lines;
        lines.retain(|line| rows.iter().any(|(id, _)| *id == line.session));
        for (id, row) in rows {
            match lines.iter_mut().find(|line| line.session == id) {
                Some(line) => line.seen(row, now),
                None => lines.push(Line::new(id, row, now)),
            }
        }
    }

    /// The tiles of what the app itself opens over a session's window, to be
    /// read, typed in or clicked there and then: the bar to find something
    /// with, what a dictation has heard, where a link goes, and what holds
    /// typing back. They are over any present or gift that lies there, as an
    /// open panel is.
    fn open_over_windows(&self) -> Vec<&TileGpu> {
        let own = [self.find_params(), self.dictation_params()];
        let own = own.into_iter().flatten().map(|(tile, _)| tile);
        let note = self.link_note_params().map(|(note, _)| &note.tile);
        let guards = self.slots.iter().flat_map(|slot| {
            let words = slot.guard_note.as_ref().map(|note| &note.tile);
            [Some(&slot.guard_face), Some(&slot.guard_button), words]
        });
        own.chain(note).chain(guards.flatten()).collect()
    }

    /// Whether something of that is at a point that takes what is clicked
    /// there.
    pub(super) fn opened_at(&self, point: Vec2) -> bool {
        let own = [self.find_params(), self.dictation_params()];
        let guard = |slot: &Slot| {
            let pose = self.shown_pose(slot)?;
            Some(self.guard_pane_params(slot, pose)?.face)
        };
        let up = [self.active, self.second.filter(|_| self.split)];
        let guards = (up.into_iter().flatten()).filter_map(|id| guard(self.slot(id)?));
        (own.into_iter().flatten().map(|(_, params)| params))
            .chain(guards)
            .any(|params| on_tile(point, &params))
    }

    /// The window's tiles, with those of what is open over a session's window
    /// taken out, to be drawn over the presents and the gifts: the rest, and
    /// those. While there is nothing for them to be over, all are left.
    pub(super) fn opened_apart<'a>(
        &self,
        tiles: Vec<(&'a TileGpu, TileParams)>,
        presents: &[santa::present::Look],
    ) -> [Vec<(&'a TileGpu, TileParams)>; 2] {
        let none_out = self.unwrapping_tiles().is_empty() && !self.filling_in();
        if presents.is_empty() && none_out {
            return [tiles, Vec::new()];
        }
        let open = self.open_over_windows();
        let (over, rest) = (tiles.into_iter())
            .partition(|(tile, _)| open.iter().any(|open| std::ptr::eq(*tile, *open)));
        [rest, over]
    }

    /// The window, given the tiles this frame draws in it. This is where
    /// each tile is told for what it is: a session's title or its window,
    /// the tag under the focused window, something open over a window, or
    /// anything else.
    fn found(&self, tiles: &[(&TileGpu, TileParams)]) -> Found {
        let title = |tile: &TileGpu| {
            let mut titles = self
                .slots
                .iter()
                .filter_map(|slot| slot.pane_label.as_ref());
            let label = titles.find(|label| std::ptr::eq(tile, &label.tile))?;
            match &label.text {
                LabelKey::Session(text) => Some((text, usize::from(label.surface.grid().cols))),
                _ => None,
            }
        };
        let under = self.tags[PROMPTS_TAG].as_ref();
        let open = self.open_over_windows();
        let is_open = |tile: &TileGpu| open.iter().any(|open| std::ptr::eq(tile, *open));
        let is_window = |tile: &TileGpu| {
            let mut slots = self.slots.iter();
            slots.any(|slot| std::ptr::eq(tile, &slot.pane_tile))
        };
        let stood = tiles.iter().map(|(tile, p)| {
            let stood = match title(tile) {
                Some((text, cols)) => Stood::Title(text, cols),
                None if under.is_some_and(|tag| std::ptr::eq(*tile, &tag.tile)) => Stood::Under,
                None if is_window(tile) => Stood::Window,
                None if is_open(tile) => Stood::Open,
                None => Stood::Other,
            };
            (stood, *p)
        });
        let up: Vec<WindowUp> = [self.active, self.second.filter(|_| self.split)]
            .into_iter()
            .flatten()
            .filter_map(|id| self.slot(id))
            .filter_map(|slot| {
                let pose = self.shown_pose(slot)?;
                let window = self.tile_params(slot, pose, true);
                Some(WindowUp {
                    session: slot.session.id,
                    window,
                    corner: (self.corner_kept(slot, pose), self.badge_radius()),
                    attended: self.attended(slot, &window),
                })
            })
            .collect();
        let sessions = self.slots.iter().map(|slot| slot.session.id).collect();
        Found::new(
            self.viewport,
            self.scale,
            self.top_inset,
            stood,
            &up,
            sessions,
        )
    }

    /// When something was last typed in this window, of which presents take
    /// notice (see `santa::present::wiggle`): a key, held down as well, what
    /// an input method composes, and all the while something is dictated.
    /// What is typed in another window, one of the app's own as well, is not
    /// typed beside them.
    fn typed_beside_presents(&self, now: Instant) -> Option<Instant> {
        if !self.window_focused {
            return None;
        }
        let dictating = self.dictating_in(crate::popout::Win::Main);
        dictating.then_some(now).or(self.last_key)
    }

    /// Let the present's time pass: take one the sleigh lets go, and have
    /// its picture ready while there is one. Returns what it needs next:
    /// frames while it is in the air, opening or fading, a frame when
    /// one at rest is due to go, a frame at each beat of a move it makes
    /// and one when the next is due (see `santa::present::wiggle`), and
    /// otherwise nothing.
    pub(super) fn tend_present(&mut self, now: Instant) -> santa::Next {
        let grounded = self.presents_grounded();
        let pixel = self.present_pixel();
        let wall = santa::present::wall();
        self.follow_lines(now);
        let typed = self.typed_beside_presents(now);
        let leaving = self.santa.lets_go(now, self.viewport, self.scale);
        let leaving = leaving.zip(pixel);
        let landing = leaving.map(|leaving| (leaving, self.about_to_land(Kind::Present, now)));
        let gift = &mut self.gift;
        // (Where it can land is as the last frame had it; which sessions
        // there are, as they are now: one closed since takes its present
        // with it.)
        if gift.present.lies() {
            gift.ground.sessions = self.slots.iter().map(|slot| slot.session.id).collect();
            // (What is typed goes to the focused session: one on its window,
            // and those at the bottom, begin no move for a while after.)
            gift.present.heard(self.active, typed);
            gift.present.snowed(gift.flakes);
        }
        if let Some(((leaving, pixel), ground)) = landing
            && gift.present.let_go(leaving, wall, &ground, pixel, None)
        {
            self.santa.gave();
            gift.gave = Some((now, None));
        }
        self.let_a_cookie_go(now);
        let card = self.let_parcels_go(now);
        let gift = &mut self.gift;
        let next = gift
            .present
            .tend(now, wall, grounded, &gift.ground, pixel, self.scale);
        // A picture for each there is, and none for one gone; and one of the
        // shadow of each that floats.
        let there: Vec<u64> = gift.present.each().collect();
        let floating: Vec<u64> = gift.present.floating().collect();
        gift.pictures.retain(|(of, ..)| there.contains(of));
        gift.shadows.retain(|(of, ..)| floating.contains(of));
        gift.look.retain(|look| there.contains(&look.of));
        for of in there {
            if self.gift.pictures.iter().any(|(had, ..)| *had == of) {
                continue;
            }
            let floats = floating.contains(&of);
            let under = if floats {
                santa::present::GLOWS_UNDER
            } else {
                0
            };
            let height = self.gift.present.height_of(of) + under;
            let width = santa::present::WIDTH;
            let (sprite, pixels) = self
                .scene
                .create_pixels(&self.gpu, width as u32, height as u32);
            (self.gift.pictures).push((of, sprite, pixels, std::cell::Cell::new(None)));
            if floats {
                let (tile, pixels) = self.shadow_pixels();
                (self.gift.shadows).push((of, tile, pixels, std::cell::Cell::new(None)));
            }
        }
        match (next, card) {
            (santa::Next::Nothing, Some(at)) => santa::Next::At(at),
            (santa::Next::At(next), Some(at)) => santa::Next::At(next.min(at)),
            (next, _) => next,
        }
    }

    /// Let go the cookie the flight has, if it is time for that: which it is, is
    /// settled now. Where there is no place for one there is none.
    fn let_a_cookie_go(&mut self, now: Instant) {
        let leaving = self.santa.lets_a_cookie_go(now, self.viewport, self.scale);
        let Some(((leaving, seed), pixel)) = leaving.zip(self.present_pixel()) else {
            return;
        };
        let cookie = self.choose_cookie(seed);
        let leaving = santa::present::Leaving {
            design: santa::present::of_cookie(cookie),
            ..leaving
        };
        let ground = self.about_to_land(Kind::Cookie, now);
        let wall = santa::present::wall();
        let presents = &mut self.gift.present;
        if presents.let_go(leaving, wall, &ground, pixel, None) {
            self.cookie_gone(cookie);
        }
    }

    /// A tile for the picture of a shadow, and its texture.
    pub(super) fn shadow_pixels(&self) -> (TileGpu, wgpu::Texture) {
        let (wide, high) = santa::present::SHADOW;
        self.scene
            .create_pixels(&self.gpu, wide as u32, high as u32)
    }

    /// The window as a present finds it this frame, and the present as it
    /// is to be drawn in it, with its picture put in its texture when
    /// that has changed. While the sleigh cannot fly (it is not the
    /// season, the snow is off, the window is too small or cannot be
    /// seen) there is neither, and nothing is worked out. Nor is it on
    /// any other frame that has no use for it (see `present_surveyed`),
    /// which is nearly every frame of the winter.
    pub(super) fn present_seen(
        &self,
        now: Instant,
        tiles: &[(&TileGpu, TileParams)],
    ) -> (santa::present::Ground, Vec<santa::present::Look>) {
        let wanted = present_surveyed(
            // (Or a card is there, or is to come.)
            self.gift.present.lies() || self.filling_in(),
            self.santa.gives() || self.santa.carries_cookie() || self.parcel_carried(),
            self.gift.survey,
        );
        let Some(pixel) = self.present_pixel().filter(|_| wanted) else {
            return Default::default();
        };
        let ground = self.present_survey(tiles);
        let wall = santa::present::wall();
        let looks = self
            .gift
            .present
            .looks(now, wall, &ground, Some(pixel), self.scale);
        for look in &looks {
            let picture = self.gift.pictures.iter().find(|(of, ..)| *of == look.of);
            if let Some((_, _, pixels, drawn)) = picture
                && drawn.get() != Some((look.design, look.shown, look.pose))
            {
                Scene::write_pixels(&self.gpu, pixels, &look.picture());
                drawn.set(Some((look.design, look.shown, look.pose)));
            }
            let under = self.gift.shadows.iter().find(|(of, ..)| *of == look.of);
            if let Some((shadow, (_, _, pixels, drawn))) = look.shadow.zip(under)
                && drawn.get() != Some(shadow.wide)
            {
                let picture = santa::present::Shadow::picture(look.design, shadow.wide);
                Scene::write_pixels(&self.gpu, pixels, &picture);
                drawn.set(Some(shadow.wide));
            }
        }
        (ground, looks)
    }

    /// The tile of the shadow under a present that floats, if it is drawn
    /// with one this frame: it goes with the present's own, just under it.
    pub(super) fn present_shadow(
        &self,
        look: &santa::present::Look,
    ) -> Option<((&TileGpu, TileParams), bool)> {
        let shadow = look.shadow?;
        let mut shadows = self.gift.shadows.iter();
        let (_, tile, ..) = shadows.find(|(of, ..)| *of == look.of)?;
        let opacity = shadow.opacity * look.opacity;
        let shadow = santa::present::Shadow { opacity, ..shadow };
        Some((
            (tile, shadow_params(&shadow, look.pixel)),
            look.over_panels(),
        ))
    }

    /// The presents' tiles as a frame draws them, from the back to the front,
    /// each with its shadow, if it has one, just under it: those that are
    /// under an open panel, and those that are over it (see
    /// `render::present_layers`).
    pub(super) fn present_tiles(
        &self,
        looks: &[santa::present::Look],
    ) -> [Vec<(&TileGpu, TileParams)>; 2] {
        let mut tiles = [Vec::new(), Vec::new()];
        for look in looks {
            for tile in [self.present_shadow(look), self.present_tile(Some(*look))] {
                let (under, over) = render::present_layers(tile);
                tiles[0].extend(under);
                tiles[1].extend(over);
            }
        }
        tiles
    }

    /// A present's tile, if it is drawn this frame, and whether it is
    /// drawn over an open panel too (see `Look::over_panels`).
    pub(super) fn present_tile(
        &self,
        look: Option<santa::present::Look>,
    ) -> Option<((&TileGpu, TileParams), bool)> {
        let look = look?;
        let picture = self.gift.pictures.iter().find(|(of, ..)| *of == look.of);
        let (_, sprite, ..) = picture?;
        let size = Vec2::from(look.picture_size());
        let center = Vec2::new(look.x, look.y) + size / 2.0;
        let params = TileParams {
            opacity: look.opacity,
            ..TileParams::plain(center.extend(0.0), size)
        };
        Some(((sprite, params), look.over_panels()))
    }

    /// The frame has drawn the presents so, on the window as it found it.
    pub(super) fn presents_drawn(
        &mut self,
        ground: santa::present::Ground,
        looks: Vec<santa::present::Look>,
        now: Instant,
    ) {
        self.gift.stands = standing(&self.gift.stands, &looks, now);
        (self.gift.ground, self.gift.look) = (ground, looks);
        self.gift.survey = false;
    }

    /// The present at rest at a point, as the last frame drew it, if one
    /// is there (the newest, where two are drawn there). One that has only
    /// just come to be there is not there for the pointer yet: it is on what
    /// is under it (see `ITS_OWN`).
    ///
    /// Nor is one there where the app has opened something over it: the bar to
    /// find something with, say, which is drawn over it and takes the click.
    pub(super) fn present_under(&self, point: Vec2) -> Option<santa::present::Look> {
        if self.opened_at(point) {
            return None;
        }
        let now = Instant::now();
        let its_own = |look: &santa::present::Look| {
            let mut stands = self.gift.stands.iter();
            stands
                .any(|one| one.of == look.of && now.saturating_duration_since(one.since) >= ITS_OWN)
        };
        let mut looks = self.gift.look.iter().rev().copied();
        looks.find(|look| press_is_the_presents(Some(*look), point) && its_own(look))
    }

    /// Where the presents are that lie at the bottom, as the last frame drew
    /// them: the left edge of each and its right.
    pub(super) fn presents_at_the_bottom(&self) -> [Option<(f32, f32)>; crate::runners::PRESENTS] {
        let mut there = [None; crate::runners::PRESENTS];
        let looks = self.gift.look.iter();
        let looks = looks.filter(|look| !look.over && look.home == santa::present::Home::Floor);
        for (place, look) in there.iter_mut().zip(looks) {
            let bounds = look.bounds();
            *place = Some((bounds.from.0, bounds.to.0));
        }
        there
    }

    /// Whether the pointer is on the window itself, with nothing open over
    /// it: no panel and no picture.
    pub(super) fn pointer_on_window(&self) -> bool {
        self.mouse_inside && !self.panel_open() && !self.viewer_over(crate::popout::Win::Main)
    }

    /// Whether the pointer is on a present at rest, to be shown as a
    /// pointing hand: it can be clicked.
    pub fn over_present(&self) -> bool {
        self.over_what_lies() || self.over_santa() || self.over_a_caller()
    }

    /// The same of a present at rest or a gift that is out alone: what is
    /// under one of those is not under the pointer. (The sleigh is gone in a
    /// moment: a link it passes over is a link still.)
    pub(super) fn over_what_lies(&self) -> bool {
        self.pointer_on_window() && self.present_under(self.mouse).is_some()
            || self.over_gift()
            || self.over_card()
    }

    /// Whether the pointer is on the sleigh while it can be caught, and not
    /// busy with something else.
    fn over_santa(&self) -> bool {
        let busy = self.selecting || self.mouse_captured || self.drag.is_some();
        let free = self.mouse_inside && !busy;
        free && self.santa.gives() && self.on_santa(Instant::now())
    }

    /// Whether the pointer is on the sleigh as it flies.
    fn on_santa(&self, now: Instant) -> bool {
        let look = self.santa.look(now, self.viewport, self.scale);
        look.is_some_and(|look| look.holds(self.mouse.into()))
    }

    /// A press where the pointer is: if it is of the left button and on the
    /// sleigh, and that has not let a present go this time, it lets one go
    /// there and then, whether or not it would have. Returns whether the
    /// press was the sleigh's. It flies over everything, an open panel or
    /// picture too, so the press is nobody else's then. For a moment after it
    /// has given one, caught or by itself, a press on it is kept as well: it
    /// was meant for it. So is the second click of a double click, where the
    /// first was, though the sleigh has flown on. Any other goes to what is
    /// under it.
    pub(super) fn press_on_santa(&mut self, button: MouseButton, now: Instant) -> bool {
        if button != MouseButton::Left {
            return false;
        }
        let on = self.on_santa(now);
        self.press_kept(on, now) || on && self.catch_santa(now)
    }

    /// Whether a press where the pointer is was meant for whoever has just let
    /// something go, `on` being whether it is on them.
    pub(super) fn press_kept(&self, on: bool, now: Instant) -> bool {
        self.gift.gave.is_some_and(|(at, clicked)| {
            let since = now.saturating_duration_since(at);
            let again = |spot: Vec2| spot.distance(self.mouse) <= SAME_SPOT * self.scale;
            on && since < JUST_GAVE || since < links::DOUBLE_CLICK && clicked.is_some_and(again)
        })
    }

    /// Something has been let go, by a click or by itself.
    pub(super) fn has_given(&mut self, clicked: bool, now: Instant) {
        self.gift.gave = Some((now, clicked.then_some(self.mouse)));
    }

    /// Have the sleigh let its present go now. Returns false if it has none
    /// to give this time, or there is no place at all for one.
    fn catch_santa(&mut self, now: Instant) -> bool {
        let leaving = self.santa.caught(now, self.viewport, self.scale);
        let Some((leaving, pixel)) = leaving.zip(self.present_pixel()) else {
            return false;
        };
        let ground = self.about_to_land(Kind::Present, now);
        let gift = &mut self.gift;
        let wall = santa::present::wall();
        if !gift.present.let_go(leaving, wall, &ground, pixel, None) {
            return false;
        }
        gift.gave = Some((now, Some(self.mouse)));
        self.santa.gave();
        true
    }

    /// Whose a press of a button is, where the pointer is now: the
    /// present's or not (see `present_press`). One on a cookie that is being
    /// eaten is kept: it was meant for another bite.
    pub(super) fn press_on_present(&self, button: MouseButton, now: Instant) -> PresentPress {
        let chewed = !self.panel_open() && self.chewed_at(self.mouse, now);
        if chewed && self.present_under(self.mouse).is_none() {
            return PresentPress::Kept;
        }
        present_press(
            self.present_under(self.mouse),
            self.gift.opened,
            self.panel_open(),
            button == MouseButton::Left,
            self.mouse,
            now,
        )
    }

    /// A click where a present lies opens it, and out comes what is in it
    /// (see `unwrapping`), and a click on a cookie eats it. Returns false if the
    /// pointer is not on one, and the click is another's. For tests, `wherever`
    /// opens the first of that kind wherever the pointer is, and `held` keeps
    /// the opening so far in, for a picture.
    pub(super) fn open_present(&mut self, wherever: Option<Kind>, held: Option<Duration>) -> bool {
        let now = Instant::now();
        let look = match wherever {
            Some(kind) => {
                let mut looks = self.gift.look.iter();
                looks
                    .find(|look| !look.over && look.kind() == kind)
                    .copied()
            }
            None => self.present_under(self.mouse),
        };
        let Some(look) = look else {
            return false;
        };
        if !self.gift.present.open(now, &look, held) {
            return false;
        }
        // (What was drawn is no longer there to be clicked; and a second
        // click there straight after is the rest of this one.)
        self.gift.look.retain(|drawn| drawn.of != look.of);
        if wherever.is_none() {
            self.gift.opened = Some((look.bounds(), now));
        }
        match look.kind() {
            Kind::Present => self.unwrap_present(&look, held),
            Kind::Cookie => self.eat_cookie(&look, held),
            Kind::Parcel => self.unwrap_parcel(&look, held),
        }
        true
    }

    /// The presents there are, or the cookies, for diagnostics (see
    /// `Present::describe`).
    pub(super) fn describe_presents(&self, kind: Kind) -> String {
        self.gift.present.describe(
            kind,
            (Instant::now(), santa::present::wall()),
            self.presents_grounded(),
            &self.gift.ground,
            self.present_pixel(),
            self.scale,
        )
    }

    /// For tests: have the next frame look the window over for where a
    /// present can be, as it does of itself only while there is one to
    /// place. A step that asks for a present draws that frame first, so
    /// that it finds the window as it is.
    pub fn survey_for_present(&mut self) {
        self.gift.survey = true;
    }

    /// For tests. `fly` sets the sleigh out now with a present to let go
    /// on its way, and `fall:FRACTION` keeps one that much of the way
    /// through its fall, with the sleigh where it would be by then, for a
    /// picture: both on the way of seed 1 or, with `:SEED` after, of
    /// another, with the present that seed gives or, with `:DESIGN` after
    /// that, the one of that number (1 to 6), let go as far along the
    /// way as that seed gives or, with `:ALONG` after that, so far (0 to
    /// 1); it floats or lands as that seed has it or, with `:floats` or
    /// `:lands` after that, as told. `rest` puts one at rest on the focused session's window,
    /// `rest:ID` on that session's and `rest:bottom` at the bottom of the
    /// app's window, each as near the middle of that edge as there is
    /// room; `rest:air:X,Y` has one float with the middle of its foot at that
    /// point of the window, or the nearest place that is clear and in sight;
    /// `rest:at:X,Y` puts one with the middle of
    /// its foot at that point whatever is there, to see who is given a
    /// click on one that lies over something; each is of the design
    /// numbered after it, if one is, and takes the place of any there are.
    /// `add` with the same after it puts one more at rest beside those
    /// there are, clear of them (up to `present::MOST`, the oldest giving
    /// way). `open` opens the first at rest as a click on it does, and
    /// `open:MS` keeps its opening that far in; `gift:GIFT[:BURST]` has
    /// the next one opened hold that gift, and `send` clicks away the
    /// gift that is out (see `unwrapping_command`); `age:SECONDS` has them
    /// lain there that much longer; `wiggle` has each at rest make a move
    /// now, or with `:MOVE` after it that one (see `present::Move`), and
    /// `wiggle:MOVE:FRACTION` keeps it that far through it (0 to 1), for a
    /// picture; `off` takes them away. Whatever cannot be done says so: a
    /// test that asks for a present and gets none must not pass for it.
    ///
    /// The steps for a cookie (`kind`) are the same, with the cookie's number or
    /// its name for the design (chance picks the one a flight lets go, if none
    /// is given), but for `eat`, which is what `open` is to a present; there is
    /// no `gift` and no `send`. Each kind's steps leave the other where it is.
    pub fn present_command(&mut self, kind: Kind, command: &str) -> Result<()> {
        use crate::valentine::{parcels::Parcel, sweets};
        use santa::present::{Aim, DESIGNS, Drop, Home, Leaving, of_cookie, of_parcel};
        let usage = || match kind {
            Kind::Cookie => anyhow::anyhow!(
                "cookie:fly[:SEED[:COOKIE[:ALONG[:floats|lands]]]]|fall:FRACTION[:SEED[:COOKIE[:ALONG[:floats|lands]]]]|rest[:ID|bottom|air:X,Y|at:X,Y[:COOKIE]]|add[:ID|bottom|air:X,Y|at:X,Y[:COOKIE]]|eat[:MS]|age:SECONDS|wiggle[:rock|lid|bounce|glint[:FRACTION]]|off: COOKIE is 1 to {} or a name such as gingerbread-man",
                cookie::COOKIES.len()
            ),
            Kind::Parcel => anyhow::anyhow!(
                "parcel:rest[:ID|bottom|air:X,Y|at:X,Y[:PARCEL]]|add[:ID|bottom|air:X,Y|at:X,Y[:PARCEL]]|open[:MS]|sweet:SWEET|send|card|age:SECONDS|wiggle[:rock|lid|bounce|glint[:FRACTION]]|off: PARCEL is arrow, letter, box, bag or card, SWEET 1 to {} or a name such as jam-tart (caller:cupid, caller:pigeon and caller:balloon bring them)",
                sweets::SWEETS.len()
            ),
            Kind::Present => anyhow::anyhow!(
                "present:fly[:SEED[:DESIGN[:ALONG[:floats|lands]]]]|fall:FRACTION[:SEED[:DESIGN[:ALONG[:floats|lands]]]]|rest[:ID|bottom|air:X,Y|at:X,Y[:DESIGN]]|add[:ID|bottom|air:X,Y|at:X,Y[:DESIGN]]|open[:MS]|gift:GIFT[:BURST]|send|age:SECONDS|wiggle[:rock|lid|bounce|glint[:FRACTION]]|off"
            ),
        };
        let name = kind.name();
        let design = |given: Option<&str>| -> Result<Option<usize>> {
            if kind == Kind::Cookie {
                let cookie = given.map(|text| cookie::named(text).ok_or_else(usage));
                return Ok(cookie.transpose()?.map(of_cookie));
            }
            if kind == Kind::Parcel {
                let parcel = given.map(|text| Parcel::named(text).ok_or_else(usage));
                return Ok(parcel.transpose()?.map(of_parcel));
            }
            let Some(number) = given.map(str::parse::<usize>).transpose()? else {
                return Ok(None);
            };
            if !(1..=DESIGNS).contains(&number) {
                anyhow::bail!("present: there are designs 1 to {DESIGNS}");
            }
            Ok(Some(number - 1))
        };
        let (now, wall) = (Instant::now(), santa::present::wall());
        let mut parts = command.split(':');
        let verb = parts.next().unwrap_or("");
        match verb {
            "off" => {
                self.gift.present.clear(kind);
                return Ok(());
            }
            "age" => {
                let secs = parts.next().ok_or_else(usage)?;
                let secs = present_number("how much older", secs, 0.0, 1e6)?;
                let more = Duration::from_secs_f32(secs);
                self.gift.present.age(kind, more);
                return Ok(());
            }
            "open" | "eat" if (verb == "eat") == (kind == Kind::Cookie) => {
                let held = parts.next().map(str::parse::<u64>).transpose()?;
                if !self.open_present(Some(kind), held.map(Duration::from_millis)) {
                    anyhow::bail!("{name}:{verb}: no {name} was at rest in the last frame");
                }
                return Ok(());
            }
            "sweet" if kind == Kind::Parcel => {
                let sweet = parts.next().and_then(sweets::named);
                self.next_sweet(sweet.ok_or_else(usage)?);
                return Ok(());
            }
            // (Offered again, as at another sight of the window.)
            "card" if kind == Kind::Parcel => {
                self.offer_card();
                return Ok(());
            }
            "send" if kind == Kind::Parcel => {
                return self.unwrapping_command(verb, &[]);
            }
            "gift" | "send" if kind == Kind::Present => {
                let rest: Vec<&str> = parts.collect();
                return self.unwrapping_command(verb, &rest);
            }
            "wiggle" => {
                let which = parts.next();
                let which = which
                    .map(|name| santa::present::Move::named(name).ok_or_else(usage))
                    .transpose()?;
                let held = parts.next();
                let held = held
                    .map(|part| present_number("how far through its move", part, 0.0, 1.0))
                    .transpose()?;
                if !self.gift.present.wiggle(now, which, held) {
                    anyhow::bail!("{name}:wiggle: no {name} is at rest");
                }
                return Ok(());
            }
            "fly" | "fall" if kind == Kind::Parcel => return Err(usage()),
            "fly" | "fall" | "rest" | "add" => {}
            _ => return Err(usage()),
        }
        let Some(pixel) = self.present_pixel() else {
            anyhow::bail!(
                "{name}:{command}: there can be no {name}: {}",
                self.presents_grounded()
                    .map_or("the window is too small", santa::Grounded::why)
            );
        };
        if verb == "rest" || verb == "add" {
            let mut floats_at = None;
            let home = match parts.next() {
                Some("bottom") => Home::Floor,
                Some(put @ ("at" | "air")) => {
                    let (x, y) = parts
                        .next()
                        .and_then(|at| at.split_once(','))
                        .ok_or_else(usage)?;
                    let x = present_number("where it is put", x, -1e6, 1e6)?;
                    let y = present_number("where it is put", y, -1e6, 1e6)?;
                    let at = Vec2::new(x, y) * self.scale;
                    floats_at = (put == "air").then_some(at);
                    Home::Put(at.x.round() as i32, at.y.round() as i32)
                }
                Some(id) => Home::Window(id.parse()?),
                None => Home::Window(self.active.ok_or_else(|| {
                    anyhow::anyhow!("{name}:rest: no session is up (try rest:bottom)")
                })?),
            };
            let design = design(parts.next())?.unwrap_or(match kind {
                Kind::Present => 0,
                Kind::Cookie => of_cookie(0),
                Kind::Parcel => of_parcel(Parcel::Arrow),
            });
            let home = match floats_at {
                Some(at) => {
                    let air = self.gift.ground.air(at.into(), design, pixel);
                    air.ok_or_else(|| {
                        anyhow::anyhow!("{name}:{command}: the window is too small for it there")
                    })?
                }
                None => home,
            };
            // (In the middle of its edge, or the nearest place to that
            // with room: for one more, clear of those there are.)
            if verb == "add" {
                let one = (design, home, 0.5);
                let ground = &self.gift.ground;
                if !self
                    .gift
                    .present
                    .rest_another(now, wall, one, ground, pixel)
                {
                    anyhow::bail!("{name}:{command}: there is no room for another {name} there");
                }
                return Ok(());
            }
            if self.gift.ground.place(home, 0.5, design, pixel).is_none() {
                anyhow::bail!("{name}:{command}: there is no room for a {name} there");
            }
            self.gift.present.rest(now, wall, design, home, 0.5);
            return Ok(());
        }
        let held = match verb {
            "fall" => {
                let part = parts.next().ok_or_else(usage)?;
                Some(present_number("how far through its fall", part, 0.0, 1.0)?)
            }
            _ => None,
        };
        let seed = parts.next().map(str::parse).transpose()?.unwrap_or(1);
        let mut drop = Drop::sure(seed, 0, 0);
        let mut baked = cookie::Drop::sure(seed, (0, 0));
        if kind == Kind::Cookie {
            (drop.along, drop.aim) = (baked.along, baked.aim);
        }
        let given = design(parts.next())?;
        let design = match kind {
            Kind::Present | Kind::Parcel => given.unwrap_or(drop.design),
            Kind::Cookie => {
                self.next_cookie(given.and_then(santa::present::cookie_of));
                of_cookie(self.choose_cookie(baked.seed))
            }
        };
        let along = match parts.next() {
            Some(along) => present_number("how far along it is let go", along, 0.0, 1.0)?,
            None => drop.along,
        };
        let floats = match parts.next() {
            Some("floats") => true,
            Some("lands") => false,
            Some(_) => return Err(usage()),
            None => drop.aim.floats,
        };
        let aim = Aim { floats, ..drop.aim };
        let drop = Drop { along, design, aim };
        self.gift.present.clear(kind);
        let Some(held) = held else {
            self.santa.fly(now, seed, None);
            if kind == Kind::Cookie {
                (baked.along, baked.aim) = (along, aim);
                self.next_cookie(santa::present::cookie_of(design));
                self.santa.carry_cookie(baked);
            } else {
                self.santa.carry(drop);
            }
            return Ok(());
        };
        let sleighs = santa::pixel(self.viewport, self.scale).unwrap_or(pixel);
        let sleigh = santa::Way::of(seed, 0, 0).place(drop.along, self.viewport, sleighs);
        let leaving = Leaving {
            aim: drop.aim,
            ..Leaving::off(sleigh, sleighs, drop.design, now)
        };
        let ground = self.about_to_land(kind, now);
        let taken = self
            .gift
            .present
            .let_go(leaving, wall, &ground, pixel, Some(held));
        let fall = self
            .gift
            .present
            .falls_for(kind, &self.gift.ground, pixel, self.scale);
        let Some(fall) = fall.filter(|_| taken) else {
            anyhow::bail!("{name}:{command}: there is nowhere for a {name} to land");
        };
        let later = fall.mul_f32(held.clamp(0.0, 1.0)).as_secs_f32();
        let along = drop.along + later / santa::CROSSING.as_secs_f32();
        self.santa.fly(now, seed, Some(along));
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::config::achievements::Group::{Cookies, Gifts};
    use santa::present::{Aim, Block, Ground, Home, Leaving, Ledge, Look, Present};

    /// A window of 1300 by 800 points at two pixels to a point, with a
    /// title bar; and a present's pixels there, and the sleigh's.
    const VIEW: (u32, u32) = (2600, 1600);

    const SCALE: f32 = 2.0;

    const INSET: f32 = 56.0;

    const PIXEL: u32 = 4;

    const SLEIGH: u32 = 6;

    /// How wide the empty border of a session's window is there, for a
    /// present.
    const BORDER: f32 = (8.0 + SPARE) * SCALE;

    /// A moment by the clock on the wall.
    const WALL: f64 = 1_800_000_000.0;

    fn metrics() -> crate::font::CellMetrics {
        crate::font::CellMetrics {
            width: 16,
            height: 34,
            baseline: 26.0,
            underline_y: 29.0,
            strike_y: 18.0,
            stroke: 2.0,
        }
    }

    fn titled(title: &str) -> LabelText {
        LabelText {
            chip: None,
            name: "storefront".into(),
            lead: String::new(),
            title: Some(title.into()),
            problem: false,
            context: Some(34),
            cap: None,
            details: vec!["opus high".into(), "opus".into()],
            paid: None,
            unsigned: false,
            rc: false,
            agents: 0,
        }
    }

    /// The tiles of a frame with one session up, placed as the app
    /// places them: the session's window, its title in the strip above
    /// it, three tags above its right corner, and the tag under its
    /// bottom-left corner.
    struct Drawn {
        window: TileParams,
        title: TileParams,
        cols: usize,
        above: Vec<TileParams>,
        under: TileParams,
    }

    fn drawn() -> Drawn {
        drawn_in(VIEW, 1, 0, 3)
    }

    /// The same in a window of another size, with one session up or two
    /// side by side: those of the one in that column, with so many tags
    /// above its right corner.
    fn drawn_in(view: (u32, u32), columns: usize, column: usize, tags: usize) -> Drawn {
        drawn_under(INSET, view, columns, column, tags)
    }

    /// And with a title bar so high, or none (it fills the screen).
    fn drawn_under(
        inset: f32,
        view: (u32, u32),
        columns: usize,
        column: usize,
        tags: usize,
    ) -> Drawn {
        drawn_celled(metrics(), inset, view, columns, column, tags)
    }

    /// And with text of another size.
    fn drawn_celled(
        cell: crate::font::CellMetrics,
        inset: f32,
        view: (u32, u32),
        columns: usize,
        column: usize,
        tags: usize,
    ) -> Drawn {
        let l = Layout::new(view, SCALE, inset, cell, columns);
        let (middle, size) = (Vec2::from(l.centers[column]), Vec2::from(l.tile));
        let window = TileParams {
            radius: 10.0 * SCALE,
            ..TileParams::plain(middle.extend(0.0), size)
        };
        let cell = cell.width as f32 * l.label_scale;
        let tag = |cells: usize| Vec2::new(cells as f32 * cell, l.label_h);
        let left = middle.x - size.x / 2.0 + 6.0 * SCALE;
        let over = middle.y - size.y / 2.0 - l.label_gap - l.label_h / 2.0;
        // The title's tile is as wide as the window has room for.
        let cols = ((size.x - 12.0 * SCALE) / cell) as usize;
        let wide = tag(cols);
        let title = TileParams::plain(Vec3::new(left + wide.x / 2.0, over, 0.0), wide);
        let mut right = middle.x + size.x / 2.0 - 30.0 * SCALE;
        let above = (0..tags)
            .map(|_| {
                let size = tag(14);
                let at = Vec3::new(right - size.x / 2.0, over, 0.0);
                right -= size.x + 6.0 * SCALE;
                TileParams::plain(at, size)
            })
            .collect();
        // (As `tag_params` puts the one for the prompts.)
        let small = tag(12);
        let under = middle.y + size.y / 2.0 + l.label_gap + small.y / 2.0;
        let under = TileParams::plain(Vec3::new(left + small.x / 2.0, under, 0.0), small);
        Drawn {
            window,
            title,
            cols,
            above,
            under,
        }
    }

    /// The window as a present finds it in a frame that draws those
    /// tiles, the session's title saying `text`.
    fn found(drawn: &Drawn, text: &LabelText) -> Ground {
        found_in(VIEW, &[(drawn, text)])
    }

    /// The window of that size as a present finds it in a frame that
    /// draws the tiles of each session that is up, the first of them the
    /// focused one (the tag under the window is under that one), each
    /// with what its title says. They are sessions 1 and 2.
    fn found_in(view: (u32, u32), up: &[(&Drawn, &LabelText)]) -> Ground {
        found_with(INSET, view, up, &[]).for_presents(BORDER)
    }

    /// All that is found there: with a title bar so high, and in each
    /// session that is up the part a present is never over, if there is one.
    fn found_with(
        inset: f32,
        view: (u32, u32),
        up: &[(&Drawn, &LabelText)],
        attended: &[Block],
    ) -> Found {
        let mut tiles = Vec::new();
        let mut windows = Vec::new();
        for (index, (drawn, text)) in up.iter().enumerate() {
            tiles.push((Stood::Window, drawn.window));
            tiles.push((Stood::Title(text, drawn.cols), drawn.title));
            if index == 0 {
                tiles.push((Stood::Under, drawn.under));
            }
            tiles.extend(drawn.above.iter().map(|tag| (Stood::Other, *tag)));
            let corner = drawn.window.center.truncate() + drawn.window.size * Vec2::new(0.5, -0.5);
            windows.push(WindowUp {
                session: index as SessionId + 1,
                window: drawn.window,
                corner: (corner, 11.0 * SCALE),
                attended: attended.get(index).copied(),
            });
        }
        let sessions = windows.iter().map(|window| window.session).collect();
        Found::new(view, SCALE, inset, tiles, &windows, sessions)
    }

    /// All that a tile takes up.
    fn block(tile: &TileParams) -> Block {
        let (middle, half) = (tile.center.truncate(), tile.size / 2.0);
        Block {
            from: (middle - half).into(),
            to: (middle + half).into(),
        }
    }

    fn close(a: &Block, b: &Block) -> bool {
        let off = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        off(a.from, b.from) < 1.0 && off(a.to, b.to) < 1.0
    }

    fn meet(a: &Block, b: &Block) -> bool {
        a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
    }

    /// A present let go so that a plain toss brings it down with the
    /// middle of its foot at `x`, and the present as it is some seconds
    /// after: where it has come to rest.
    fn let_go_for(ground: &Ground, x: f32) -> Option<(Present, Look, Instant)> {
        let now = Instant::now();
        let leaving = Leaving {
            design: 0,
            // (A plain toss carries it 20 of the sleigh's pixels on.)
            from: (x - 20.0 * SLEIGH as f32, 700.0),
            sleigh: SLEIGH,
            at: now,
            sure: false,
            aim: Aim::LANDS,
        };
        let mut present = Present::default();
        if !present.let_go(leaving, WALL, ground, PIXEL, None) {
            return None;
        }
        let later = now + Duration::from_secs(5);
        present.tend(later, WALL + 5.0, None, ground, Some(PIXEL), SCALE);
        let look = present.look(later, WALL + 5.0, ground, Some(PIXEL), SCALE)?;
        Some((present, look, later))
    }

    #[test]
    fn a_present_may_lie_over_what_is_in_the_window_and_a_visitor_keeps_clear_of_it_all() {
        let drawn = drawn();
        let text = titled("fixing the checkout");
        let line = Block {
            from: (100.0, 1400.0),
            to: (2500.0, 1428.0),
        };
        let up = [(&drawn, &text)];
        let ground = found_with(INSET, VIEW, &up, &[line]).for_presents(BORDER);
        let has = |blocks: &[Block], tile: &TileParams| {
            blocks.iter().any(|taken| close(taken, &block(tile)))
        };
        // Never over the window's own buttons, nor over the line that is
        // being typed at in the session: those two, and nothing else.
        let buttons = Block {
            from: (0.0, 0.0),
            to: (144.0, INSET),
        };
        assert_eq!(ground.taken, [buttons]);
        assert_eq!(ground.passing, [line]);
        // Over all the rest it may lie: the tags above the window and the
        // one under it, the words of the title, and the window itself, of
        // which only the part that is written in counts. The title bar and
        // the window's border count for nothing.
        for tag in drawn.above.iter().chain([&drawn.under]) {
            assert!(has(&ground.lain_on, tag));
        }
        let window = block(&drawn.window);
        let written = Block {
            from: (window.from.0 + BORDER, window.from.1 + BORDER),
            to: (window.to.0 - BORDER, window.to.1 - BORDER),
        };
        assert_eq!(ground.written.len(), 1);
        assert!(close(&ground.written[0], &written));
        // (What is written there is looked for only as one is let go.)
        assert!(ground.words.is_empty());
        assert!(!has(&ground.lain_on, &drawn.window) && !has(&ground.lain_on, &drawn.title));
        assert_eq!(ground.sinks, BORDER);
        // A visitor, who is not to be clicked away, keeps clear of all of
        // it, of the title bar, and of the place kept at the window's
        // corner; the tag under the window is told apart.
        let visitors = found_with(INSET, VIEW, &up, &[line]).for_visitors();
        assert_eq!(visitors.lain_on.len(), 1);
        assert!(has(&visitors.lain_on, &drawn.under));
        assert!(!has(&visitors.taken, &drawn.under));
        for tile in drawn.above.iter().chain([&drawn.window]) {
            assert!(has(&visitors.taken, tile));
        }
        let bar = Block {
            from: (0.0, 0.0),
            to: (2600.0, INSET),
        };
        assert!(visitors.taken.contains(&bar));
        let button = |taken: &Block| {
            let middle = (
                (taken.from.0 + taken.to.0) / 2.0,
                (taken.from.1 + taken.to.1) / 2.0,
            );
            (middle.0 - window.to.0).abs() < 1.0 && (middle.1 - window.from.1).abs() < 1.0
        };
        assert!(visitors.taken.iter().any(button));
        // The edges to rest on are the same for both: the window's top, less
        // its round corners, and the bottom of the app's window, less its
        // own.
        assert_eq!((&ground.sessions, &visitors.sessions), (&vec![1], &vec![1]));
        assert_eq!(ground.ledges, visitors.ledges);
        assert_eq!(ground.ledges.len(), 2);
        let top = ground.ledges[0];
        assert_eq!(top.home, Home::Window(1));
        assert!((top.y - window.from.1).abs() < 1.0);
        assert!((top.from - window.from.0 - 20.0).abs() < 1.0);
        assert!((top.to - window.to.0 + 20.0).abs() < 1.0);
        let floor = Ledge {
            home: Home::Floor,
            y: 1600.0,
            from: 20.0,
            to: 2580.0,
        };
        assert_eq!(ground.ledges[1], floor);
        // At the bottom one reaches up over the window's edge, and no
        // further than its border: what is written there is all in sight.
        let high = (santa::present::HEIGHT as u32 - 8) * PIXEL;
        assert!(1600.0 - high as f32 >= window.to.1 - BORDER);
        // With a short title there is room above the window, and what
        // the sleigh lets go over the window is tossed up there: clear
        // of the title and the tags.
        let (_, look, _) = let_go_for(&ground, window.from.0 + 900.0).unwrap();
        let lies = look.bounds();
        assert!(!look.over && (lies.to.1 - window.from.1).abs() < 1.0);
        assert!(!ground.lain_on.iter().any(|block| meet(block, &lies)));
        // With a title that fills the strip above, it drops; and one that
        // lies at the bottom over the tag there is not moved off it.
        let ground = found(&drawn, &titled(&"long ".repeat(80)));
        let (mut present, look, now) = let_go_for(&ground, window.from.0 + 900.0).unwrap();
        assert_eq!(look.bounds().to.1, 1600.0);
        let tag = block(&drawn.under);
        let share = (tag.from.0 + 60.0 - floor.from) / (floor.to - floor.from);
        present.rest(now, WALL, 0, Home::Floor, share);
        let look = present.look(now, WALL, &ground, Some(PIXEL), SCALE);
        let lies = look.unwrap().bounds();
        assert_eq!(lies.to.1, 1600.0);
        assert!(meet(&lies, &tag), "{lies:?} {tag:?}");
        // Something open over a session's window (the bar to find something
        // with, what holds typing back) is not to be lain over, and a tile
        // of any other kind is.
        let tiles = [(Stood::Open, drawn.under), (Stood::Other, drawn.above[0])];
        let open = Found::new(VIEW, SCALE, INSET, tiles, &[], vec![]).for_presents(BORDER);
        assert!(has(&open.passing, &drawn.under) && !has(&open.lain_on, &drawn.under));
        assert!(has(&open.lain_on, &drawn.above[0]) && !has(&open.passing, &drawn.above[0]));
        // A tile that is not drawn (it has faded out, or is cut off
        // altogether where the stack is scrolled) takes up nothing.
        let faded = TileParams {
            opacity: 0.0,
            ..drawn.under
        };
        let cut = TileParams {
            clip: Some((0.0, 10.0)),
            ..drawn.above[0]
        };
        let tiles = [(Stood::Open, faded), (Stood::Other, cut)];
        let none = Found::new(VIEW, SCALE, 0.0, tiles, &[], vec![]).for_presents(BORDER);
        assert!(
            none.lain_on.is_empty()
                && none.written.is_empty()
                && none.taken.is_empty()
                && none.passing.is_empty()
        );
    }

    #[test]
    fn a_present_nearly_always_finds_a_place_however_the_window_is_laid_out() {
        use santa::present::{Drop, MOST};
        // At two pixels to a point that is 528 points by 150: a point
        // less either way and the sleigh does not fly, so there are no
        // presents.
        const SMALL: (u32, u32) = (1056, 300);
        assert!(santa::pixel(SMALL, SCALE).is_some());
        assert_eq!(santa::pixel((SMALL.0 - 2, SMALL.1), SCALE), None);
        assert_eq!(santa::pixel((SMALL.0, SMALL.1 - 2), SCALE), None);
        let long = "long ".repeat(80);
        let titles = ["fix", "fixing the checkout", &long].map(titled);
        // Windows of all sizes from that one up, with a title bar and (on
        // the whole screen) without; one session's window up, or two side by
        // side; under a title of a word, of a few, and one that fills the
        // strip above the window, with no tags there or some; with nothing
        // in the windows a present is never over but the line being typed
        // at, wherever that is; and the flights of many hours, each letting
        // its present go where it does: more of them, one after another,
        // than may lie there.
        let views = [SMALL, (1400, 840), (2600, 1600), (3456, 2234)];
        let (mut rates, mut sunk) = (Vec::new(), 0);
        for view in views {
            let sleighs = santa::pixel(view, SCALE).unwrap();
            let (mut all, mut none, mut windows) = (0, 0, 0);
            for (inset, columns, which, tags, row) in (0..96).map(|n| {
                let inset = if n % 4 == 3 { 0.0 } else { INSET };
                (inset, 1 + n % 2, n / 2 % 3, n / 6 % 4, n / 24)
            }) {
                let text = &titles[which];
                let drawn: Vec<Drawn> = (0..columns)
                    .map(|column| drawn_under(inset, view, columns, column, tags))
                    .collect();
                let up: Vec<_> = drawn.iter().map(|drawn| (drawn, text)).collect();
                let typed: Vec<Block> = drawn
                    .iter()
                    .map(|drawn| {
                        // (The last row there is, the one before, and so on.)
                        let window = block(&drawn.window);
                        let foot = window.to.1 - 16.0 - row as f32 * 34.0;
                        Block {
                            from: (window.from.0, foot - 34.0 + SPARE * SCALE),
                            to: (window.to.0, foot - SPARE * SCALE),
                        }
                    })
                    .collect();
                let ground = found_with(inset, view, &up, &typed).for_presents(BORDER);
                assert_eq!(ground.ledges.len(), columns + 1);
                for seed in 1..=30u64 {
                    let now = Instant::now();
                    let mut present = Present::default();
                    for flight in 0..8u64 {
                        let hour = 3600 * (seed * 16 + flight) as i64;
                        let drop = Drop::sure(seed, hour, 0);
                        let sleigh = santa::Way::of(seed, hour, 0).place(drop.along, view, sleighs);
                        let at = now + Duration::from_secs(5 * flight);
                        let wall = WALL + 5.0 * flight as f64;
                        let leaving = Leaving::off(sleigh, sleighs, drop.design, at);
                        let before = present.each().count();
                        let taken = present.let_go(leaving, wall, &ground, PIXEL, None);
                        assert_eq!(present.each().count(), before + usize::from(taken));
                        if before < MOST {
                            all += 1;
                            none += usize::from(!taken);
                        }
                        let later = at + Duration::from_secs(4);
                        present.tend(later, wall + 4.0, None, &ground, Some(PIXEL), SCALE);
                        let looks = present.looks(later, wall + 4.0, &ground, Some(PIXEL), SCALE);
                        // Each that was taken has somewhere to be, on an edge
                        // (or on a window's border just under it, where there
                        // is little room above), all of it in sight, and
                        // clear of every other and of what it is never over.
                        assert_eq!(looks.len(), present.each().count());
                        assert!(looks.len() <= MOST);
                        for (index, look) in looks.iter().enumerate() {
                            let lies = look.bounds();
                            let on = ground.ledges.iter().find(|ledge| {
                                // (On a whole pixel, as an edge need not be.)
                                (-0.5..=BORDER + 0.5).contains(&(lies.to.1 - ledge.y))
                                    && ledge.from <= lies.from.0
                                    && lies.to.0 <= ledge.to
                            });
                            let on = on.unwrap_or_else(|| panic!("{view:?} {look:?}"));
                            assert!(lies.from.1 >= 0.0 && lies.to.1 <= view.1 as f32);
                            let lower = lies.to.1 - on.y > 0.5;
                            sunk += usize::from(lower);
                            assert!(inset == 0.0 || !lower, "{view:?} {look:?}");
                            for taken in ground.taken.iter().chain(&ground.passing) {
                                assert!(!meet(taken, &lies), "{look:?} {taken:?}");
                            }
                            for other in &looks[index + 1..] {
                                assert!(!meet(&other.bounds(), &lies), "{look:?} {other:?}");
                            }
                            if index + 1 == looks.len() && taken {
                                windows += usize::from(on.home != Home::Floor);
                            }
                        }
                    }
                }
            }
            // Of a hundred a couple at the most find none, and that only in
            // the smallest window. A good part of them lie on a window, and a
            // good part at the bottom.
            let rate = none as f64 / all as f64;
            println!("{view:?}: {none} of {all} not taken, {windows} on a window");
            rates.push(rate);
            let share = windows as f64 / (all - none) as f64;
            assert!((0.1..=0.9).contains(&share), "{view:?}: {share}");
        }
        assert!(sunk > 0);
        assert!(rates[0] < 0.02, "{rates:?}");
        assert!(rates[1..].iter().all(|rate| *rate == 0.0), "{rates:?}");
    }

    #[test]
    fn at_any_size_of_text_one_at_the_bottom_stays_put_for_a_question_and_covers_next_to_nothing() {
        // The text from the smallest that can be read to a large one, in
        // windows of all heights: a present at the bottom, under a session
        // that asks a question all over its window.
        let text = titled("fixing the checkout");
        let (mut lower, mut most) = (0, 0.0f32);
        for height in (18..=60).step_by(2) {
            let cell = crate::font::CellMetrics {
                width: height / 2,
                height,
                ..metrics()
            };
            for tall in (600..1700).step_by(26) {
                let view = (2000, tall);
                let drawn = drawn_celled(cell, INSET, view, 1, 0, 2);
                let window = block(&drawn.window);
                let asked = Block {
                    from: (window.from.0, window.from.1 + BORDER),
                    to: (window.to.0, window.to.1 - BORDER),
                };
                let up = [(&drawn, &text)];
                let calm = found_with(INSET, view, &up, &[]).for_presents(BORDER);
                let question = found_with(INSET, view, &up, &[asked]).for_presents(BORDER);
                let now = Instant::now();
                let mut present = Present::default();
                present.rest(now, WALL, 0, Home::Floor, 0.5);
                let lies = |ground: &Ground| {
                    let look = present.look(now, WALL, ground, Some(PIXEL), SCALE);
                    look.unwrap()
                };
                let was = lies(&calm);
                assert_eq!(lies(&question), was, "{height} {tall}");
                let bounds = was.bounds();
                most = most.max(asked.to.1 - bounds.from.1);
                assert!((tall as f32..=tall as f32 + 8.0).contains(&bounds.to.1));
                lower += usize::from(bounds.to.1 > tall as f32);
            }
        }
        // (Three points of the last row at the very most, with the smallest
        // text, whose rows are nine high.)
        assert!(lower > 100, "{lower}");
        assert!(most <= 6.0, "{most}");
    }

    #[test]
    fn a_click_is_a_presents_only_once_that_has_been_where_it_is_for_a_moment() {
        let now = Instant::now();
        let at = |ms: u64| now + Duration::from_millis(ms);
        let ground = found(&drawn(), &titled("fixing the checkout"));
        let mut present = Present::default();
        let mut looks = |x: i32, y: i32| {
            present.rest(now, WALL, 0, Home::Put(x, y), 0.5);
            let mut looks = present.looks(now, WALL, &ground, Some(PIXEL), SCALE);
            looks[0].of = 7;
            looks
        };
        let since = |stands: &[Stands]| stands.iter().map(|one| one.since).collect::<Vec<_>>();
        // From the frame it is first drawn at rest in; none for one in the
        // air.
        let mut flying = looks(900, 800);
        flying[0].over = true;
        assert!(standing(&[], &flying, at(0)).is_empty());
        let lay = standing(&[], &looks(900, 800), at(16));
        assert_eq!(since(&lay), [at(16)]);
        // Where it is still at the next, it has been there since then; going
        // up with the snow under it, a pixel at a time and far in all, as
        // well.
        let mut stands = lay;
        for step in 1..=20 {
            stands = standing(&stands, &looks(900, 800 - 4 * step), at(100 * step as u64));
            assert_eq!(since(&stands), [at(16)]);
        }
        // Moved aside, it has only just come to be there; so has another,
        // and one that comes into sight again.
        stands = standing(&stands, &looks(960, 720), at(3000));
        assert_eq!(since(&stands), [at(3000)]);
        let mut other = looks(960, 720);
        other[0].of = 8;
        assert_eq!(since(&standing(&stands, &other, at(4000))), [at(4000)]);
        let gone = standing(&stands, &[], at(4000));
        assert!(gone.is_empty());
        assert_eq!(
            since(&standing(&gone, &looks(960, 720), at(5000))),
            [at(5000)]
        );
    }

    /// A workspace of the app's own (see `dictating::tests::workspace`), in
    /// the winter, drawn a frame at a time.
    pub(in crate::workspace) struct Wintry {
        pub(in crate::workspace) w: crate::workspace::dictating::tests::Alone,
        view: wgpu::TextureView,
        _winter: snow::tests::Winter,
    }

    impl Wintry {
        pub(in crate::workspace) fn new() -> Option<Wintry> {
            let winter = snow::tests::Winter::come();
            let w = crate::workspace::dictating::tests::workspace()?;
            let view = Self::target(&w.gpu, w.viewport.0, w.viewport.1);
            let mut wintry = Wintry {
                w,
                view,
                _winter: winter,
            };
            wintry.frame();
            Some(wintry)
        }

        fn target(gpu: &Gpu, width: u32, height: u32) -> wgpu::TextureView {
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("a test's window"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::gpu::TEXTURE_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            target.create_view(&Default::default())
        }

        /// Something to draw in, for a window that has another size now.
        pub(in crate::workspace) fn resize(&mut self) {
            let (width, height) = self.w.viewport;
            self.view = Self::target(&self.w.gpu, width, height);
        }

        pub(in crate::workspace) fn frame(&mut self) {
            self.w.pump();
            self.w.render(&self.view).unwrap();
        }

        /// A present put there by a step, drawn, with the pointer on it.
        pub(in crate::workspace) fn present(&mut self, step: &str) {
            self.w.survey_for_present();
            self.frame();
            self.w.present_command(Kind::Present, step).unwrap();
            self.frame();
            let bounds = self.w.gift.look[0].bounds();
            let at = (Vec2::from(bounds.from) + Vec2::from(bounds.to)) / 2.0;
            self.w.mouse_move(at.x, at.y);
        }

        /// The presents that lie there have been where they are for so long.
        pub(in crate::workspace) fn stood(&mut self, long: Duration) {
            for one in &mut self.w.gift.stands {
                one.since = Instant::now().checked_sub(long).unwrap();
            }
        }

        /// They have only just come to be there, however long this machine
        /// takes over the rest.
        fn just_come(&mut self) {
            for one in &mut self.w.gift.stands {
                one.since = Instant::now() + Duration::from_secs(600);
            }
        }

        /// Whatever was opened is over and gone.
        pub(in crate::workspace) fn emptied(&mut self) {
            self.w.unwrapping_goes_by(Duration::from_secs(20));
            self.frame();
            assert_eq!(self.w.describe_unwrapping(), "opened: none");
        }

        /// The line being typed at, all across the window so far above its
        /// bottom, as the next click finds it.
        pub(in crate::workspace) fn typed_at(&mut self, above: (f32, f32)) -> (Vec2, Vec2) {
            let (wide, high) = (self.w.viewport.0 as f32, self.w.viewport.1 as f32);
            let line = Block {
                from: (0.0, high - above.0),
                to: (wide, high - above.1),
            };
            self.w.gift.ground.passing = vec![line];
            (line.from.into(), line.to.into())
        }

        /// Something is typed at a session's program, which gives it back; and
        /// when that was. (What is typed before it has started may be lost, on a
        /// busy machine: whoever waits for it types it again now and then.)
        pub(in crate::workspace) fn types(&mut self, session: SessionId, text: &str) -> Instant {
            let guard_on = self.w.options.config.billing_guard;
            let slot = self.w.slot_mut(session).unwrap();
            let leave = slot.leave(guard_on, Sent::Passing).unwrap();
            slot.session.text(text, leave);
            Instant::now()
        }

        pub(in crate::workspace) fn click(&mut self) {
            self.w.mouse_button(MouseButton::Left, true);
            self.w.mouse_button(MouseButton::Left, false);
        }
    }

    #[test]
    fn a_click_just_as_one_comes_to_be_there_goes_to_what_is_under_it() {
        let Some(mut t) = Wintry::new() else { return };
        // On the tag for the prompts, where a click opens them.
        t.w.survey_for_present();
        t.frame();
        let (_, tag) = t.w.tag_params(PROMPTS_TAG).unwrap();
        let foot = tag.center.y + 15.0;
        t.present(&format!("rest:at:{},{foot}:1", tag.center.x));
        // It has only just come to be there: the pointer is on the tag, and
        // the click is the tag's.
        t.just_come();
        t.w.mouse_move(tag.center.x, tag.center.y);
        assert!(t.w.present_under(t.w.mouse).is_none() && !t.w.over_present());
        assert_eq!(t.w.hover, Hover::Tag(PROMPTS_TAG));
        t.click();
        assert!(t.w.prompts.is_some() && t.w.gift.present.lies());
        t.w.prompts = None;
        t.frame();
        assert_eq!(t.w.gift.look.len(), 1);
        // Once it has been there for a moment, both are the present's.
        t.stood(ITS_OWN);
        t.w.mouse_move(tag.center.x + 1.0, tag.center.y);
        assert!(t.w.over_present());
        assert_eq!(t.w.hover, Hover::None);
        t.click();
        assert!(t.w.prompts.is_none() && t.w.gift.look.is_empty());
    }

    #[test]
    fn a_gift_is_had_from_the_click_whatever_comes_between() {
        let Some(mut t) = Wintry::new() else { return };
        let had = |t: &Wintry, number: u64| {
            let records = t.w.options.config.achievements.records(Gifts);
            let one = records.iter().find(|record| record.number == number);
            one.map(|record| record.count)
        };
        // Opened, and the window is hidden a moment later: the gift is
        // nowhere to be seen, and is had.
        t.w.present_command(Kind::Present, "gift:teddy-bear")
            .unwrap();
        t.present("rest:bottom:1");
        assert_eq!(had(&t, 2), None);
        t.stood(ITS_OWN);
        t.click();
        assert_eq!(had(&t, 2), Some(1));
        t.frame();
        assert!(t.w.describe_unwrapping().starts_with("opened: 1: "));
        t.w.set_window_visible(false);
        t.frame();
        assert_eq!(t.w.describe_unwrapping(), "opened: none");
        t.w.set_window_visible(true);
        t.frame();
        assert_eq!(had(&t, 2), Some(1));
        // The same where the session is not shown any more.
        t.w.present_command(Kind::Present, "gift:rocket").unwrap();
        t.present("rest:1:2");
        t.stood(ITS_OWN);
        t.click();
        let id = t.w.active.take();
        t.frame();
        assert_eq!(t.w.describe_unwrapping(), "opened: none");
        t.w.active = id;
        t.frame();
        assert_eq!(had(&t, 4), Some(1));
        // Watched all the way, it is had once, and no more.
        t.w.present_command(Kind::Present, "gift:kite").unwrap();
        t.present("rest:bottom:3");
        t.stood(ITS_OWN);
        t.click();
        for _ in 0..4 {
            t.w.unwrapping_goes_by(Duration::from_secs(4));
            t.frame();
            assert_eq!(had(&t, 6), Some(1));
        }
        assert_eq!(t.w.describe_unwrapping(), "opened: none");
    }

    #[test]
    fn a_gift_is_written_to_the_settings_file_at_the_click_and_it_is_new_by_the_file() {
        let Some(mut t) = Wintry::new() else { return };
        let name = format!("hexcode-gift-had-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, "{ \"pet\": true }\n").unwrap();
        t.w.options.config_path = Some(path.clone());
        let written = |number: u64| {
            let (read, problem) = Config::load(&path);
            assert_eq!(problem, None);
            let records = read.achievements.records(Gifts).to_vec();
            let one = records.into_iter().find(|record| record.number == number);
            one.map(|record| record.count)
        };
        let open = |t: &mut Wintry, gift: &str| {
            t.w.present_command(Kind::Present, &format!("gift:{gift}"))
                .unwrap();
            t.present("rest:bottom:1");
            t.stood(ITS_OWN);
            t.click();
            let new = t.w.gift_is_new().unwrap();
            t.emptied();
            new
        };
        // At the click, before a frame has come of it: in the file, which
        // holds what it held besides.
        t.w.present_command(Kind::Present, "gift:teddy-bear")
            .unwrap();
        t.present("rest:bottom:1");
        assert_eq!(written(2), None);
        t.stood(ITS_OWN);
        t.click();
        assert_eq!(written(2), Some(1));
        assert_eq!(t.w.gift_is_new(), Some(true));
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"pet\""));
        t.emptied();
        // Had once more, it is counted, and is not new.
        assert!(!open(&mut t, "teddy-bear"));
        assert_eq!(written(2), Some(2));
        // Another copy of the app has written one there of which this one
        // knows nothing: that is not new either, and is counted after it.
        let elsewhere = crate::config::Change::Opened {
            group: Gifts,
            number: 4,
            at: crate::config::achievements::now(),
        };
        Config::save(&path, &elsewhere).unwrap();
        assert!(!t.w.options.config.achievements.has_now(Gifts, 4));
        assert!(!open(&mut t, "rocket"));
        assert_eq!(written(4), Some(2));
        // And one this copy remembers, but which the file does not say was
        // had (it has been put back as it was): new.
        let kite = crate::config::Change::Opened {
            group: Gifts,
            number: 6,
            at: crate::config::achievements::now(),
        };
        t.w.options.config.apply(&kite);
        assert!(open(&mut t, "kite"));
        assert_eq!(written(6), Some(1));
        std::fs::remove_file(&path).unwrap();
    }

    /// Whether two stretches of the window have anything in common.
    fn share(a: &(Vec2, Vec2), b: &(Vec2, Vec2)) -> bool {
        a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all()
    }

    #[test]
    fn a_gift_comes_to_rest_off_the_line_that_is_typed_at() {
        let Some(mut t) = Wintry::new() else { return };
        // Opened at the bottom, the gift is over its box; with the line being
        // typed at just there, or a question, it is not.
        for typed in [false, true, false] {
            t.w.present_command(Kind::Present, "gift:teddy-bear")
                .unwrap();
            t.present("rest:bottom:1");
            t.stood(ITS_OWN);
            t.w.gift.ground.passing = Vec::new();
            let line = typed.then(|| t.typed_at((60.0, 45.0)));
            t.click();
            let aside = t.w.gift_aside().unwrap();
            assert_eq!(aside == (0, 0), !typed, "{aside:?}");
            let [gift, name] = t.w.gifts_rest()[0];
            assert!(line.is_none_or(|line| !share(&gift, &line) && !share(&name, &line)));
            // (Nothing of it is there when the next is opened, which it
            // would keep off as well.)
            t.emptied();
        }
    }

    #[test]
    fn gifts_opened_side_by_side_keep_off_one_another_and_all_of_them_off_the_line() {
        let Some(mut t) = Wintry::new() else { return };
        let mut crowded = 0;
        for (count, typed) in [(2, false), (2, true), (3, true), (5, true)] {
            t.w.gift.present.clear(Kind::Present);
            t.present("rest:bottom:2");
            for _ in 1..count {
                t.frame();
                t.w.present_command(Kind::Present, "add:bottom:2").unwrap();
            }
            t.frame();
            let line = t.typed_at((60.0, 45.0));
            if !typed {
                t.w.gift.ground.passing = Vec::new();
            }
            // (Five of the largest there are.)
            for gift in [
                "squeaky-pizza",
                "rocking-horse",
                "mittens",
                "kite",
                "toy-squirrel",
            ] {
                if t.w.gift.present.lies() && !t.w.gift.look.is_empty() {
                    t.w.present_command(Kind::Present, &format!("gift:{gift}"))
                        .unwrap();
                    t.w.present_command(Kind::Present, "open").unwrap();
                }
            }
            let rest = t.w.gifts_rest();
            assert_eq!(rest.len(), count);
            for (index, [gift, name]) in rest.iter().enumerate() {
                assert!(!typed || !share(gift, &line), "{count}: gift {index}");
                assert!(!typed || !share(name, &line), "{count}: name {index}");
                for [other, its_name] in &rest[..index] {
                    assert!(!share(name, its_name), "{count}: {index}");
                    let over = share(gift, other);
                    assert!(count > 2 || !over, "{count} {typed}: {index}");
                    crowded += usize::from(over);
                }
            }
            // And there they stay, whatever each does over its name.
            let names = |t: &Wintry| t.w.gifts_rest().into_iter().map(|[_, name]| name);
            let places: Vec<(Vec2, Vec2)> = names(&t).collect();
            t.w.unwrapping_goes_by(santa::gift::opening::NAMED_AT + Duration::from_millis(200));
            for _ in 0..12 {
                t.w.unwrapping_goes_by(Duration::from_millis(97));
                t.frame();
                let tiles = t.w.unwrapping_tiles();
                let shown: Vec<(Vec2, Vec2)> = (tiles.iter().skip(count))
                    .map(|(_, p)| {
                        let (middle, half) = (p.center.truncate(), p.size / 2.0);
                        (middle - half, middle + half)
                    })
                    .collect();
                assert_eq!(shown, places);
            }
            t.emptied();
        }
        // (With as many as there may be there is not room for all.)
        assert!(crowded > 0);
    }

    impl Wintry {
        /// A cookie put there by a step, drawn, with the pointer on it.
        pub(in crate::workspace) fn cookie(&mut self, step: &str) -> Look {
            self.w.survey_for_present();
            self.frame();
            self.w.present_command(Kind::Cookie, step).unwrap();
            self.frame();
            let mut looks = self.w.gift.look.iter().rev();
            let look = *looks.find(|look| look.kind() == Kind::Cookie).unwrap();
            let bounds = look.bounds();
            let at = (Vec2::from(bounds.from) + Vec2::from(bounds.to)) / 2.0;
            self.w.mouse_move(at.x, at.y);
            self.stood(ITS_OWN);
            look
        }
    }

    #[test]
    fn a_flight_lets_its_cookie_go_and_the_present_as_ever_and_one_that_is_caught_too() {
        let Some(mut t) = Wintry::new() else { return };
        let flown = |t: &mut Wintry, caught: bool| {
            t.w.present_command(Kind::Present, "off").unwrap();
            t.w.present_command(Kind::Cookie, "off").unwrap();
            // The present at once, and the cookie a second later and more.
            let began = Instant::now();
            t.w.present_command(Kind::Present, "fly:3:2:0.4:floats")
                .unwrap();
            let cookie = cookie::Drop {
                along: 0.55,
                ..cookie::Drop::sure(3, (0, 0))
            };
            t.w.santa.carry_cookie(cookie);
            t.frame();
            if caught {
                assert!(t.w.catch_santa(Instant::now()));
            }
            while t.w.santa.carries_cookie() || t.w.santa.gives() {
                assert!(began.elapsed() < Duration::from_secs(60), "it keeps them");
                t.frame();
                if began.elapsed() < Duration::from_millis(3100) {
                    // (Not yet: it goes later than the present.)
                    assert!(
                        t.w.describe_presents(Kind::Cookie)
                            .starts_with("cookie: none")
                    );
                }
                thread::sleep(Duration::from_millis(5));
            }
            let of = |kind| t.w.describe_presents(kind);
            (of(Kind::Present), of(Kind::Cookie))
        };
        for caught in [false, true] {
            // (A frame may come so late here that the flight is over: then it
            // has let none go, and nothing is to be told of it.)
            let (present, cookie) = flown(&mut t, caught);
            if !t.w.santa.flying() {
                continue;
            }
            assert!(present.starts_with("present: "), "{present}");
            assert!(!present.contains("none"), "{present}");
            assert!(cookie.starts_with("cookie: "), "{cookie}");
            assert!(!cookie.contains("none"), "{cookie}");
        }
    }

    #[test]
    fn a_click_eats_a_cookie_and_nothing_under_it_and_its_name_comes_up_there() {
        let Some(mut t) = Wintry::new() else { return };
        for (step, floats) in [("rest:air:400,300:bell", true), ("rest:bottom:bell", false)] {
            let look = t.cookie(step);
            assert_eq!(look.shadow.is_some(), floats);
            assert!(t.w.over_present());
            let focused = t.w.active;
            t.click();
            assert!(t.w.gift.look.is_empty());
            t.frame();
            let said = t.w.describe_unwrapping();
            assert!(said.starts_with("opened: 1: cookie=bell bitten"), "{said}");
            // Two more clicks, for the two bites that are left, are its own; one
            // beside it is not, nor one once it is gone.
            let press = |t: &Wintry, after: u64| {
                let at = Instant::now() + Duration::from_millis(after);
                t.w.press_on_present(MouseButton::Left, at)
            };
            assert_eq!(press(&t, 300), PresentPress::Kept);
            assert_eq!(press(&t, 750), PresentPress::Kept);
            assert_eq!(press(&t, 1500), PresentPress::Passes);
            let on = t.w.mouse;
            t.w.mouse_move(on.x + 60.0, on.y);
            assert_eq!(press(&t, 300), PresentPress::Passes);
            t.w.mouse_move(on.x, on.y);
            assert_eq!(t.w.active, focused);
            // Its shadow is there while there is some of it, and then its name,
            // under where it was.
            let tiles = |t: &Wintry| t.w.unwrapping_tiles().len();
            assert_eq!(tiles(&t), 1 + usize::from(floats));
            t.w.unwrapping_goes_by(Duration::from_millis(1700));
            t.frame();
            assert_eq!(tiles(&t), 2 + usize::from(floats));
            let [cookie, name] = t.w.cookies_eaten()[0];
            let bounds = look.bounds();
            assert!((cookie.0 - Vec2::from(bounds.from)).abs().max_element() < 1.0);
            // (At the bottom of the window it comes up as far as it takes.)
            assert!(name.1.y <= t.w.viewport.1 as f32, "{name:?}");
            let below = name.0.y - cookie.1.y;
            assert_eq!((0.0..=8.0).contains(&below), floats, "{cookie:?} {name:?}");
            let (plate, _) = santa::gift::opening::name_tag_size("bell");
            let middle = name.0.x + (plate as u32 * look.pixel) as f32 / 2.0;
            let off = middle - (cookie.0.x + cookie.1.x) / 2.0;
            assert!(off.abs() <= look.pixel as f32, "{cookie:?} {name:?}");
            // No gift is out, that a click would send away.
            assert!(t.w.gifts_rest().is_empty() && !t.w.over_gift());
            assert!(t.w.present_command(Kind::Present, "send").is_err());
            // It is all over sooner than a present has opened.
            t.w.unwrapping_goes_by(Duration::from_millis(2400));
            t.frame();
            assert_eq!(t.w.describe_unwrapping(), "opened: none");
            assert_eq!(tiles(&t), 0);
            t.w.gift.opened = None;
        }
    }

    #[test]
    fn a_gift_comes_out_where_it_would_if_there_were_no_cookie_beside_it() {
        let rests = |cookie: bool| {
            let mut t = Wintry::new()?;
            t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
            t.resize();
            t.present("rest:air:700,300:1");
            if cookie {
                let step = "add:air:700,240:iced-star";
                t.w.present_command(Kind::Cookie, step).unwrap();
                t.frame();
                assert_eq!(t.w.gift.look.len(), 2);
            }
            (t.w.present_command(Kind::Present, "gift:teddy-bear")).unwrap();
            t.w.present_command(Kind::Present, "open").unwrap();
            Some(t.w.gifts_rest()[0])
        };
        assert_eq!(rests(true), rests(false));
    }

    #[test]
    fn a_click_on_what_is_opened_over_a_cookie_that_is_eaten_is_not_kept() {
        let Some(mut t) = Wintry::new() else { return };
        t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
        t.resize();
        t.w.find_open();
        t.frame();
        let (_, bar) = t.w.find_params().unwrap();
        let middle = bar.center.truncate();
        t.w.find_close();
        t.frame();
        let step = format!("rest:air:{},{}:snowman", middle.x, middle.y + 20.0);
        t.cookie(&step);
        t.w.present_command(Kind::Cookie, "eat:200").unwrap();
        t.frame();
        let [(from, to), _] = t.w.cookies_eaten()[0];
        assert!(middle.cmpge(from).all() && middle.cmplt(to).all());
        t.w.mouse_move(middle.x, middle.y);
        let press = |t: &Wintry| t.w.press_on_present(MouseButton::Left, Instant::now());
        assert!(matches!(press(&t), PresentPress::Kept));
        t.w.find_open();
        t.frame();
        assert!(!matches!(press(&t), PresentPress::Kept));
    }

    #[test]
    fn a_gift_that_has_not_been_had_comes_out_more_often_than_one_that_has() {
        let Some(mut t) = Wintry::new() else { return };
        let all = santa::gift::GIFTS.len();
        let new = |t: &Wintry| {
            let draws = 20_000u64;
            let chosen = (0..draws).map(|seed| t.w.choose_gift(seed * 0x9e37_79b9, false));
            chosen.filter(|gift| *gift < 10).count() as f64 / draws as f64
        };
        // None had: the first ten come as often as any ten do.
        let even = 10.0 / all as f64;
        assert!((new(&t) - even).abs() < 0.02, "{}", new(&t));
        // All the others had, as the settings file has it: each of the ten is
        // three times as likely as one of those.
        for gift in &santa::gift::GIFTS[10..] {
            let number = u64::from(gift.number);
            let now = crate::config::achievements::now();
            t.w.options.config.achievements.had(Gifts, number, now);
        }
        let more = 30.0 / (30.0 + (all - 10) as f64);
        assert!((new(&t) - more).abs() < 0.02, "{} {more}", new(&t));
        // Of the ten, had but for one: that one, and not the one beside it.
        for gift in santa::gift::GIFTS[..10]
            .iter()
            .filter(|gift| gift.number != 5)
        {
            let number = u64::from(gift.number);
            let now = crate::config::achievements::now();
            t.w.options.config.achievements.had(Gifts, number, now);
        }
        let mut counts = vec![0; all];
        for seed in 0..20_000u64 {
            counts[t.w.choose_gift(seed * 0x9e37_79b9, false)] += 1;
        }
        let most = (0..all).max_by_key(|gift| counts[*gift]).unwrap();
        assert_eq!(santa::gift::GIFTS[most].number, 5, "{counts:?}");
    }

    #[test]
    fn a_cookie_is_written_to_the_settings_file_at_the_click_and_is_new_only_once() {
        let Some(mut t) = Wintry::new() else { return };
        let name = format!("hexcode-cookie-had-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, "{ \"pet\": true }\n").unwrap();
        t.w.options.config_path = Some(path.clone());
        let written = |group, number: u64| {
            let (read, problem) = Config::load(&path);
            assert_eq!(problem, None);
            read.achievements.get(group, number).map(|one| one.count)
        };
        for times in 1..=2 {
            t.cookie("rest:bottom:reindeer");
            t.click();
            assert_eq!(written(Cookies, 10), Some(times));
            assert_eq!(t.w.gift_is_new(), Some(times == 1));
            t.emptied();
        }
        // (The camera has the same number among the gifts, or near it: none of
        // those has been had.)
        assert_eq!(written(Gifts, 10), None);
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"pet\""));
        // It is not picked for a while once it has been let go.
        let mut lately = Vec::new();
        for seed in 0..200 {
            let next = t.w.choose_cookie(seed);
            assert!(!lately[lately.len().saturating_sub(cookie::NOT_AGAIN)..].contains(&next));
            t.w.cookie_gone(next);
            lately.push(next);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_present_is_let_go_where_a_cookie_is_eaten_and_a_cookie_is_not() {
        let Some(mut t) = Wintry::new() else { return };
        t.cookie("rest:air:400,300:bell");
        t.click();
        t.frame();
        let own: Vec<Block> = (t.w.cookies_eaten().iter().flatten())
            .map(|(from, to)| Block {
                from: (*from).into(),
                to: (*to).into(),
            })
            .collect();
        assert_eq!(own.len(), 2);
        let now = Instant::now();
        let around = |kind| t.w.about_to_land(kind, now).passing;
        assert!(own.iter().all(|one| around(Kind::Cookie).contains(one)));
        assert!(!own.iter().any(|one| around(Kind::Present).contains(one)));
    }

    #[test]
    fn a_cookie_goes_at_once_with_the_season_and_the_snow_and_comes_by_no_step_then() {
        let Some(mut t) = Wintry::new() else { return };
        t.cookie("rest:bottom:1");
        t.w.options.config.snow = false;
        t.frame();
        t.w.options.config.snow = true;
        t.frame();
        assert!(
            t.w.describe_presents(Kind::Cookie)
                .starts_with("cookie: none")
        );
        // One that is being eaten as well.
        t.cookie("rest:bottom:1");
        t.click();
        t.frame();
        t.w.options.config.snow = false;
        t.frame();
        assert_eq!(t.w.describe_unwrapping(), "opened: none");
        assert!(t.w.present_command(Kind::Cookie, "rest:bottom").is_err());
        assert!(t.w.present_command(Kind::Cookie, "fly").is_err());
    }

    #[test]
    fn the_steps_for_cookies_say_what_they_cannot_do_and_leave_the_presents() {
        let Some(mut t) = Wintry::new() else { return };
        t.present("rest:bottom:1");
        for step in [
            "rest:air:300,200:3",
            "add:air:500,200:Santa-hat",
            "add:air:700,200",
        ] {
            t.cookie(step);
        }
        let said = t.w.describe_presents(Kind::Cookie);
        for name in ["cookies: 3: ", "iced-star", "santa-hat", "gingerbread-man"] {
            assert!(said.contains(name), "{said}");
        }
        assert!(
            t.w.describe_presents(Kind::Present)
                .starts_with("present: resting design=1")
        );
        for step in [
            "rest:bottom:25",
            "rest:bottom:toast",
            "open",
            "gift:kite",
            "send",
            "what",
        ] {
            assert!(t.w.present_command(Kind::Cookie, step).is_err(), "{step}");
        }
        assert!(t.w.present_command(Kind::Present, "eat").is_err());
        t.w.present_command(Kind::Cookie, "age:1930").unwrap();
        t.frame();
        assert!(
            t.w.describe_presents(Kind::Cookie)
                .starts_with("cookie: none")
        );
        assert!(!t.w.describe_presents(Kind::Present).contains("none"));
        t.w.present_command(Kind::Cookie, "fall:0.5:4:snowman")
            .unwrap();
        t.frame();
        let said = t.w.describe_presents(Kind::Cookie);
        assert!(
            said.contains("snowman") && said.contains("(held)"),
            "{said}"
        );
        t.cookie("rest:bottom:4");
        t.w.present_command(Kind::Cookie, "eat:400").unwrap();
        t.frame();
        let said = t.w.describe_unwrapping();
        assert!(
            said.contains("cookie=christmas-tree bitten twice 0.4s (held)"),
            "{said}"
        );
    }

    #[test]
    fn a_key_held_down_and_what_is_composed_or_dictated_is_typing_beside_a_present() {
        use crate::popout::Win;
        let Some(mut t) = Wintry::new() else { return };
        t.present("rest:bottom:1");
        let key = |key: Key, action: KeyAction| KeyInput {
            key,
            mods: Mods::empty(),
            action,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        };
        // What the present is told, by the next frame, of what was done.
        fn told(t: &mut Wintry, what: impl FnOnce(&mut Workspace)) -> bool {
            t.w.last_key = None;
            t.frame();
            assert_eq!(t.w.gift.present.typed(), [None]);
            what(&mut t.w);
            t.frame();
            t.w.gift.present.typed()[0].is_some()
        }
        // A key that goes down, and one held down; not one let go, nor a
        // modifier alone, however long it is held.
        for (which, action, typing) in [
            (Key::A, KeyAction::Press, true),
            (Key::A, KeyAction::Repeat, true),
            (Key::ArrowDown, KeyAction::Repeat, true),
            (Key::A, KeyAction::Release, false),
            (Key::ShiftLeft, KeyAction::Press, false),
            (Key::MetaLeft, KeyAction::Repeat, false),
            (Key::ControlLeft, KeyAction::Release, false),
        ] {
            let told = told(&mut t, |w| {
                w.key(&key(which, action));
            });
            assert_eq!(told, typing, "{which:?} {action:?}");
        }
        // What an input method composes, before any of it is typed; not its
        // letting go of it.
        assert!(told(&mut t, |w| w.compose_in(Win::Main, "e", None)));
        assert!(!told(&mut t, |w| w.compose_in(Win::Main, "", None)));
        // A dictation while it listens, words or none, and until its last are
        // settled; not one that is still on its way.
        let step =
            |step: &'static str| move |w: &mut Workspace| w.dictate_step(Win::Main, step).unwrap();
        assert!(!told(&mut t, step("start")));
        t.w.dictate_step(Win::Main, "listening").unwrap();
        t.w.last_key = None;
        t.frame();
        assert!(t.w.gift.present.typed()[0].is_some());
        t.w.dictate_step(Win::Main, "hear:and then").unwrap();
        t.frame();
        assert!(t.w.gift.present.typed()[0].is_some());
        t.w.dictation_cancel();
        assert!(!told(&mut t, |_| ()));
        // With the keyboard in another window, what is typed there is not
        // typed here.
        assert!(!told(&mut t, |w| {
            w.set_window_focused(false);
            w.last_key = Some(Instant::now());
        }));
        t.w.set_window_focused(true);
        assert!(told(&mut t, |w| w.last_key = Some(Instant::now())));
    }

    #[test]
    fn under_an_open_picture_or_a_panel_the_pointer_is_on_no_present() {
        let Some(mut t) = Wintry::new() else { return };
        t.present("rest:bottom:1");
        t.stood(ITS_OWN);
        assert!(t.w.over_present());
        // A picture opens under the pointer, which does not move.
        let id = t.w.active.unwrap();
        t.w.viewer.open_for_test(crate::popout::Win::Main, id);
        assert!(!t.w.over_present());
        t.w.viewer.shut_for_test();
        assert!(t.w.over_present());
        // And a panel: the settings, or what has changed in the project.
        t.w.settings_command("achievements").unwrap();
        assert!(!t.w.over_present());
        t.w.settings = None;
        assert!(t.w.over_present());
        t.w.open_changes();
        assert!(t.w.panel_open() && !t.w.over_present());
    }

    #[test]
    fn those_at_the_bottom_are_told_to_whoever_comes_by() {
        let Some(mut t) = Wintry::new() else { return };
        assert_eq!(
            t.w.presents_at_the_bottom(),
            [None; crate::runners::PRESENTS]
        );
        t.present("rest:1:1");
        assert_eq!(
            t.w.presents_at_the_bottom(),
            [None; crate::runners::PRESENTS]
        );
        t.present("rest:bottom:3");
        let bounds = t.w.gift.look[0].bounds();
        let told = t.w.presents_at_the_bottom();
        assert_eq!(told[0], Some((bounds.from.0, bounds.to.0)));
        assert!(told[1..].iter().all(Option::is_none));
        // And it is they who are told: the band they come along has it.
        assert_eq!(t.w.runner_band().presents, told);
    }

    /// Who a press at a point goes to. The present is asked as
    /// `mouse_button` asks it, with the function it calls; only a press
    /// that passes goes on to what is under the pointer, here a tag or the
    /// window itself.
    fn goes_to(press: PresentPress, tag: &TileParams, point: Vec2) -> &'static str {
        match press {
            PresentPress::Opens => "the present, which opens",
            PresentPress::Kept => "the present",
            PresentPress::Passes if on_tile(point, tag) => "the tag",
            PresentPress::Passes => "what is there",
        }
    }

    #[test]
    fn a_present_lying_on_a_tag_takes_the_click_and_once_it_is_open_the_tag_does() {
        let drawn = drawn();
        let ground = found(&drawn, &titled("fixing the checkout"));
        // One over the tag under the window, one over a tag above it, each
        // half on the tag and half beyond its end.
        for (tile, foot) in [
            (&drawn.under, VIEW.1 as f32),
            (&drawn.above[1], block(&drawn.window).from.1),
        ] {
            let tag = block(tile);
            let now = Instant::now();
            let mut present = Present::default();
            let on = Home::Put(tag.to.0 as i32, foot as i32);
            present.rest(now, WALL, 0, on, 0.5);
            let look = present.look(now, WALL, &ground, Some(PIXEL), SCALE);
            let lying = look.unwrap();
            let lies = lying.bounds();
            assert!(lies.from.0 < tag.to.0 && lies.to.0 > tag.to.0, "{lies:?}");
            let row = (lies.from.1.max(tag.from.1) + tag.to.1) / 2.0;
            let on_both = Vec2::new(tag.to.0 - 4.0, row);
            let on_the_tag = Vec2::new(tag.from.0 + 10.0, row);
            let on_the_present = Vec2::new(tag.to.0 + 4.0, row);
            let elsewhere = Vec2::new(tag.to.0 + 400.0, foot - 4.0);
            assert!(on_tile(on_both, tile) && on_tile(on_the_tag, tile));
            let press = |look, opened, point, left, at| {
                let whose = present_press(look, opened, false, left, point, at);
                goes_to(whose, tile, point)
            };
            // A click where it lies on the tag is the present's, and opens
            // it: the tag is not clicked. So is one on the rest of it. One on
            // the part of the tag it does not cover is the tag's, and one on
            // neither goes where it would.
            for on_it in [on_both, on_the_present] {
                let whose = press(look, None, on_it, true, now);
                assert_eq!(whose, "the present, which opens");
            }
            assert_eq!(press(look, None, on_the_tag, true, now), "the tag");
            assert_eq!(press(look, None, elsewhere, true, now), "what is there");
            // The other buttons on it are the present's too, and nothing
            // comes of them: they do not go through to the tag, nor would
            // they to a terminal under it.
            assert_eq!(press(look, None, on_both, false, now), "the present");
            assert_eq!(press(look, None, on_the_tag, false, now), "the tag");
            // The click opens it. While it opens it is not there to be
            // clicked (what opens it draws it), but a press where it lay, so
            // soon after, is the rest of a double click on it: that is kept
            // from the tag too, with any button. Beside where it lay it is
            // not.
            let opened = Some((lies, now));
            assert!(present.open(now, &lying, None));
            let soon = now + Duration::from_millis(120);
            present.tend(soon, WALL + 0.1, None, &ground, Some(PIXEL), SCALE);
            let opening = present.look(soon, WALL + 0.1, &ground, Some(PIXEL), SCALE);
            assert_eq!(opening, None);
            assert_eq!(press(opening, opened, on_both, true, soon), "the present");
            assert_eq!(press(opening, opened, on_both, false, soon), "the present");
            assert_eq!(press(opening, opened, on_the_tag, true, soon), "the tag");
            let last = now + links::DOUBLE_CLICK - Duration::from_millis(1);
            assert_eq!(press(None, opened, on_both, true, last), "the present");
            // After that the same click is the tag's.
            let after = now + links::DOUBLE_CLICK;
            present.tend(after, WALL + 1.0, None, &ground, Some(PIXEL), SCALE);
            let gone = present.look(after, WALL + 1.0, &ground, Some(PIXEL), SCALE);
            assert_eq!(gone, None);
            assert_eq!(press(gone, opened, on_both, true, after), "the tag");
            assert_eq!(press(gone, None, on_both, true, after), "the tag");
            // A panel open over the window, with its backdrop, is in front
            // of a present at rest: a press then is the panel's, wherever it
            // is, and the present stays shut. Nor is a press kept from a
            // panel that has opened since the present did.
            let panel = |look, opened, left| present_press(look, opened, true, left, on_both, now);
            assert_eq!(panel(look, None, true), PresentPress::Passes);
            assert_eq!(panel(look, None, false), PresentPress::Passes);
            assert_eq!(panel(None, opened, true), PresentPress::Passes);
        }
        // One still in the air takes no press.
        let now = Instant::now();
        let leaving = Leaving {
            design: 0,
            from: (900.0, 700.0),
            sleigh: SLEIGH,
            at: now,
            sure: false,
            aim: Aim::LANDS,
        };
        let mut present = Present::default();
        assert!(present.let_go(leaving, WALL, &ground, PIXEL, None));
        let early = now + Duration::from_millis(300);
        let flying = present.look(early, WALL + 0.3, &ground, Some(PIXEL), SCALE);
        let Some(Block { from, to }) = flying.map(|look| look.bounds()) else {
            panic!("it is in the air and is drawn");
        };
        let middle = (Vec2::from(from) + Vec2::from(to)) / 2.0;
        let whose = present_press(flying, None, false, true, middle, early);
        assert_eq!(whose, PresentPress::Passes);
    }

    #[test]
    fn the_line_typed_at_is_where_the_cursor_stays_and_not_where_it_passes() {
        let now = Instant::now();
        let at = |ms: u64| now + Duration::from_millis(ms);
        let mut line = Line::new(1, Some(40), now);
        assert_eq!(line.settled, Some(40));
        // A program prints: the cursor is in one row and another from frame
        // to frame, and the line stays where it was.
        for step in 0..20u64 {
            line.seen(Some(if step % 2 == 0 { 45 } else { 40 }), at(50 * step));
            assert_eq!(line.settled, Some(40), "{step}");
        }
        // It stays in a row: that is the line, once it has for a while.
        line.seen(Some(45), at(1000));
        line.seen(Some(45), at(1399));
        assert_eq!(line.settled, Some(40));
        line.seen(Some(45), at(1400));
        assert_eq!(line.settled, Some(45));
        // Out of sight (the terminal is scrolled up), there is none.
        line.seen(None, at(1500));
        line.seen(None, at(2000));
        assert_eq!(line.settled, None);
    }

    #[test]
    fn only_a_frame_with_a_present_to_place_looks_the_window_over() {
        // Nearly every frame of the winter: no present, and no flight
        // with one to give. Nothing is looked for.
        assert!(!present_surveyed(false, false, false));
        // One in the air, at rest or opening has to be placed; a flight
        // that has one still to give needs to know where it can land;
        // and a test's step asks for it before it puts one somewhere.
        assert!(present_surveyed(true, false, false));
        assert!(present_surveyed(false, true, false));
        assert!(present_surveyed(false, false, true));
        // A sleigh asks for nothing before it flies, and nothing once it has
        // given its present; until then it does, for it may be caught, one
        // that would let nothing go by itself as well.
        let now = Instant::now();
        let mut sleigh = santa::Santa::new(santa::SEED, false);
        assert!(!sleigh.gives());
        sleigh.fly(now, 1, None);
        assert!(sleigh.gives() && !sleigh.carries());
        sleigh.carry(santa::present::Drop::sure(1, 0, 0));
        assert!(sleigh.gives() && sleigh.carries());
        let mut let_go = 0;
        for frame in 0..432 {
            let at = now + Duration::from_secs_f64(f64::from(frame) / 60.0);
            sleigh.tend(at, None, None);
            // (It carries it until the frame it lets it go.)
            assert_eq!(sleigh.carries(), let_go == 0, "frame {frame}");
            if sleigh.lets_go(at, VIEW, SCALE).is_some() {
                let_go += 1;
                // (Not taken, it could be caught for it still.)
                assert!(sleigh.gives());
                sleigh.gave();
            }
            assert_eq!(sleigh.gives(), let_go == 0, "frame {frame}");
        }
        assert_eq!(let_go, 1);
        assert!(!present_surveyed(false, sleigh.gives(), false));
    }

    #[test]
    fn a_click_on_the_sleigh_has_it_let_one_present_go_and_no_more() {
        let Some(mut t) = Wintry::new() else { return };
        // Where the middle of a picture of it is, kept so far along its way.
        let held = |t: &mut Wintry, along: &str| {
            t.w.present_command(Kind::Present, "off").unwrap();
            t.w.santa_command(&format!("at:{along}")).unwrap();
            t.frame();
            t.w.gift.gave = None;
            let now = Instant::now();
            let look = t.w.santa.look(now, t.w.viewport, t.w.scale).unwrap();
            let size = look.pixel as f32;
            // (On the pile and the driver, and between the reindeers' legs.)
            let on = Vec2::new(look.x + 24.0 * size, look.y + 24.0 * size);
            assert!(look.holds(on.into()));
            (on, look)
        };
        // The same flight as it was, its present given.
        let held_again = |t: &mut Wintry, along: &str, on: Vec2| {
            t.w.santa_command(&format!("at:{along}")).unwrap();
            t.w.santa.gave();
            t.w.mouse_move(on.x, on.y);
        };
        let count = |t: &Wintry| t.w.gift.present.each().count();
        for along in ["0.3", "0.5", "0.62", "0.8"] {
            let (on, look) = held(&mut t, along);
            // Beside it a click is not its own, and the pointer no hand.
            let beside = Vec2::new(look.x - 40.0, look.y);
            t.w.mouse_move(beside.x, beside.y);
            assert!(!t.w.over_present());
            assert!(!t.w.press_on_santa(MouseButton::Left, Instant::now()));
            // On it, only the left button's is; and one present comes of it.
            t.w.mouse_move(on.x, on.y);
            assert!(t.w.over_present(), "{along}");
            assert!(!t.w.press_on_santa(MouseButton::Right, Instant::now()));
            assert_eq!(count(&t), 0);
            t.w.mouse_button(MouseButton::Left, true);
            assert_eq!(count(&t), 1, "{along}");
            // The second click of a double click is kept, also where the
            // sleigh has flown on from; and any later one goes to what is
            // under it: there is no other present.
            assert!(!t.w.over_present());
            assert!(t.w.press_on_santa(MouseButton::Left, Instant::now()));
            t.w.santa.land();
            assert!(t.w.press_on_santa(MouseButton::Left, Instant::now()));
            t.w.mouse_move(on.x + 40.0, on.y);
            assert!(!t.w.press_on_santa(MouseButton::Left, Instant::now()));
            held_again(&mut t, along, on);
            let later = Instant::now() + JUST_GAVE;
            assert!(!t.w.press_on_santa(MouseButton::Left, later));
            assert_eq!(count(&t), 1);
            t.frame();
        }
        // Over an open panel too, which the click leaves as it is, beside
        // that as well, where a click closes it.
        for along in ["0.5", "0.95"] {
            let (on, _) = held(&mut t, along);
            t.w.open_settings();
            t.frame();
            t.w.mouse_move(on.x, on.y);
            t.w.mouse_button(MouseButton::Left, true);
            assert!(t.w.panel_open() && count(&t) == 1, "{along}");
        }
        t.w.apply_settings(crate::settings::Action::Close);
        // One it lets go by itself is its one as well: a click just after
        // goes nowhere, and brings no other.
        t.w.present_command(Kind::Present, "off").unwrap();
        t.w.present_command(Kind::Present, "fly:1:2:0.02").unwrap();
        t.w.gift.gave = None;
        let began = Instant::now();
        while count(&t) == 0 {
            assert!(began.elapsed() < Duration::from_secs(60), "it lets none go");
            t.frame();
        }
        assert!(!t.w.santa.gives());
        assert!(t.w.gift.gave.is_some_and(|(_, clicked)| clicked.is_none()));
        let (on, _) = held(&mut t, "0.5");
        held_again(&mut t, "0.5", on);
        t.w.gift.gave = Some((Instant::now(), None));
        assert!(t.w.press_on_santa(MouseButton::Left, Instant::now()));
        assert_eq!(count(&t), 0);
        // With five there already it has it still, and can be caught later.
        let (on, _) = held(&mut t, "0.5");
        t.w.mouse_move(on.x, on.y);
        for _ in 0..santa::present::MOST {
            t.w.survey_for_present();
            t.frame();
            let _ = t.w.present_command(Kind::Present, "add:bottom");
        }
        t.frame();
        if count(&t) == santa::present::MOST {
            assert!(!t.w.press_on_santa(MouseButton::Left, Instant::now()));
            assert!(t.w.santa.gives());
        }
    }

    #[test]
    fn a_link_the_sleigh_passes_over_is_a_link_still() {
        let Some(mut t) = Wintry::new() else { return };
        t.w.santa_command("at:0.5").unwrap();
        t.frame();
        let look = t.w.santa.look(Instant::now(), t.w.viewport, t.w.scale);
        let look = look.unwrap();
        let size = look.pixel as f32;
        let on = Vec2::new(look.x + 24.0 * size, look.y + 24.0 * size);
        // The whole of the terminal is links (what is typed at its program
        // comes back).
        t.w.santa.land();
        let id = t.w.active.unwrap();
        // (Two of them to a line, which the window has room for: a line that
        // is broken in two has a row of next to nothing after it.)
        let line = "https://example.com/a/page ".repeat(2) + "\n";
        let row = t.w.slot(id).unwrap().session.grid().cell_h as f32;
        let mut typed = t.types(id, &line.repeat(40));
        t.w.mouse_move(on.x, on.y);
        let began = Instant::now();
        while !t.w.over_link() {
            assert!(began.elapsed() < Duration::from_secs(60), "no link there");
            if typed.elapsed() > Duration::from_secs(1) {
                typed = t.types(id, &line.repeat(40));
            }
            thread::sleep(Duration::from_millis(5));
            t.frame();
            // (It may lie between two of them; or in a row where what is
            // typed and what comes back of it have run into each other, on a
            // machine that is busy: every other time it is a row lower.)
            let gone = began.elapsed().as_millis();
            let (aside, down) = ((gone % 40) as f32, (gone / 40 % 2) as f32);
            t.w.mouse_move(on.x + aside - 20.0, on.y + down * row);
        }
        let on = t.w.mouse;
        // He comes, and it is one all the while, and after.
        t.w.santa_command("at:0.5").unwrap();
        t.w.mouse_move(on.x, on.y);
        assert!(t.w.over_present() && !t.w.over_what_lies());
        assert!(t.w.pointer_link().is_some());
        // A press on it that is kept back is his if it comes to that: it is
        // no click on the link any more.
        t.w.santa.land();
        t.w.mouse_button(MouseButton::Left, true);
        assert!(t.w.clicks.holding());
        t.w.santa_command("at:0.5").unwrap();
        t.frame();
        t.w.mouse_button(MouseButton::Left, true);
        assert!(!t.w.clicks.holding());
        assert_eq!(t.w.gift.present.each().count(), 1);
        t.w.mouse_button(MouseButton::Left, false);
        assert!(t.w.take_links().is_empty());
        // Not a hand while something is being dragged or selected, here or in
        // a program that has the mouse.
        t.w.santa_command("at:0.5").unwrap();
        assert!(t.w.over_present());
        t.w.selecting = true;
        assert!(!t.w.over_what_lies() && !t.w.over_santa());
        (t.w.selecting, t.w.mouse_captured) = (false, true);
        assert!(!t.w.over_santa());
        t.w.mouse_captured = false;
    }

    #[test]
    fn a_present_the_sleigh_lets_go_that_is_not_taken_is_not_given() {
        let Some(mut t) = Wintry::new() else { return };
        // Five are there: the one it lets go is not taken, and it has it
        // still, to be caught for once there is room.
        for n in 0..santa::present::MOST {
            t.w.survey_for_present();
            t.frame();
            let at = 60 + 130 * n;
            t.w.present_command(
                Kind::Present,
                &format!("{}:at:{at},300", ["add", "rest"][usize::from(n == 0)]),
            )
            .unwrap();
        }
        t.frame();
        assert_eq!(t.w.gift.present.each().count(), santa::present::MOST);
        let before: Vec<u64> = t.w.gift.present.each().collect();
        t.w.santa.fly(Instant::now(), 1, None);
        t.w.santa.carry(santa::present::Drop {
            along: 0.0,
            design: 1,
            aim: Aim::LANDS,
        });
        t.frame();
        assert!(!t.w.santa.carries() && t.w.santa.gives());
        assert_eq!(t.w.gift.present.each().collect::<Vec<_>>(), before);
        assert!(t.w.gift.gave.is_none());
    }

    /// Another session that runs `cat`, shown.
    fn another(t: &mut Wintry) -> SessionId {
        let cat = Launch::Command {
            argv: vec!["/bin/cat".to_owned(), "-".to_owned()],
            cwd: Some(std::env::temp_dir()),
        };
        let id = t.w.spawn(cat).unwrap();
        t.w.activate(id);
        id
    }

    /// The session that is up has these lines on its screen.
    fn writes(t: &mut Wintry, lines: &str) {
        let id = t.w.active.unwrap();
        let guard_on = t.w.options.config.billing_guard;
        let slot = t.w.slot_mut(id).unwrap();
        let leave = slot.leave(guard_on, Sent::Passing).unwrap();
        slot.session.text(lines, leave);
        let last = lines.trim_end().lines().last().unwrap().to_owned();
        let began = Instant::now();
        while t.w.slot(id).unwrap().session.text_cell(&last).is_none() {
            assert!(began.elapsed() < Duration::from_secs(60), "nothing written");
            thread::sleep(Duration::from_millis(5));
            t.frame();
        }
    }

    /// The part of the window the presents there keep to themselves, as they
    /// are drawn.
    fn all_of(t: &Wintry) -> Vec<Block> {
        t.w.gift.look.iter().map(Look::bounds).collect()
    }

    #[test]
    fn one_that_floats_is_the_windows_and_stays_whatever_becomes_of_the_sessions() {
        let Some(mut t) = Wintry::new() else { return };
        let first = t.w.active.unwrap();
        // One that lies on the first session's window, for comparison, and
        // one in the air over the middle of it.
        t.present(&format!("rest:{first}:2"));
        t.w.present_command(Kind::Present, "add:air:500,400:1")
            .unwrap();
        t.w.gift.present.calm();
        t.frame();
        let floats = |t: &Wintry| -> Option<(f32, f32)> {
            let mut looks = t.w.gift.look.iter();
            let look = looks.find(|look| look.floats())?;
            // (At its lowest: it goes up and down.)
            let shadow = look.shadow.unwrap();
            Some((look.x, shadow.at.1))
        };
        let was = floats(&t).unwrap();
        assert_eq!(t.w.gift.look.len(), 2);
        // Another session is shown in the first one's place: the one on its
        // window goes with it, and the other is where it was.
        let second = another(&mut t);
        let settled = |t: &mut Wintry| {
            for slot in &mut t.w.slots {
                slot.snap();
            }
            t.frame();
            t.frame();
        };
        settled(&mut t);
        assert_eq!(t.w.gift.look.len(), 1);
        assert_eq!(floats(&t), Some(was));
        // Two side by side, and one again.
        t.w.toggle_split();
        settled(&mut t);
        assert_eq!(floats(&t), Some(was));
        t.w.toggle_split();
        // The one that is up goes into a window of its own, and comes back.
        t.w.activate(second);
        settled(&mut t);
        assert!(t.w.pop_out(second, (700, 500), 1.0, 0.0).unwrap());
        settled(&mut t);
        assert_eq!(floats(&t), Some(was));
        assert!(t.w.pop_in(second));
        // Both are closed, one after the other: with none left it is there
        // still, and the one on the window is gone with its session.
        t.w.activate(first);
        t.w.close_active();
        settled(&mut t);
        assert_eq!(floats(&t), Some(was));
        assert_eq!(t.w.gift.present.each().count(), 1);
        t.w.close_active();
        settled(&mut t);
        assert!(t.w.slots.is_empty());
        assert_eq!(floats(&t), Some(was));
        // The window is made smaller and larger: at the same share of it.
        for size in [(710, 340), (1800, 1000), (800, 600)] {
            t.w.set_viewport(size, 1.0, 0.0).unwrap();
            t.resize();
            settled(&mut t);
            let (x, y) = floats(&t).unwrap();
            let bounds = all_of(&t)[0];
            assert!(bounds.from.0 >= 0.0 && bounds.from.1 >= 0.0);
            assert!(bounds.to.0 <= size.0 as f32 && bounds.to.1 <= size.1 as f32);
            let share = (x / size.0 as f32, y / size.1 as f32);
            let wanted = (was.0 / 800.0, was.1 / 600.0);
            assert!((share.0 - wanted.0).abs() < 0.06 && (share.1 - wanted.1).abs() < 0.12);
        }
        assert_eq!(floats(&t), Some(was));
    }

    #[test]
    fn a_click_opens_one_in_mid_air_and_one_beside_it_goes_where_it_would() {
        let Some(mut t) = Wintry::new() else { return };
        t.present("rest:air:500,300:1");
        t.stood(ITS_OWN);
        let bounds = all_of(&t)[0];
        let middle = (Vec2::from(bounds.from) + Vec2::from(bounds.to)) / 2.0;
        // Beside it, above it, and on its shadow: not its own.
        for beside in [
            Vec2::new(bounds.from.0 - 3.0, middle.y),
            Vec2::new(bounds.to.0 + 3.0, middle.y),
            Vec2::new(middle.x, bounds.from.1 - 3.0),
            Vec2::new(middle.x, bounds.to.1 + 9.0),
        ] {
            t.w.mouse_move(beside.x, beside.y);
            assert!(!t.w.over_present(), "{beside:?}");
            t.click();
            assert_eq!(t.w.gift.look.len(), 1, "{beside:?}");
            t.w.mouse_button(MouseButton::Left, false);
        }
        // It goes up and down a few pixels: that is no moving about, for
        // which a click on it would have to wait.
        let since = t.w.gift.stands[0].since;
        t.w.gift.look[0].y -= 4.0;
        let up = standing(&t.w.gift.stands, &t.w.gift.look, Instant::now());
        assert_eq!(up[0].since, since);
        // On it, the pointer is a hand, and a click opens it.
        t.w.mouse_move(middle.x, middle.y);
        assert!(t.w.over_present());
        t.click();
        assert!(t.w.gift.look.is_empty());
        t.frame();
        assert!(t.w.describe_unwrapping().starts_with("opened: 1: "));
        // Under an open panel it is not to be clicked.
        t.emptied();
        t.present("rest:air:500,300:1");
        t.stood(ITS_OWN);
        assert!(t.w.over_present());
        t.w.open_settings();
        assert!(!t.w.over_present());
        assert_eq!(
            t.w.press_on_present(MouseButton::Left, Instant::now()),
            PresentPress::Passes
        );
    }

    #[test]
    fn a_gift_out_of_one_that_floated_has_a_shadow_under_it_for_as_long_as_it_is_there() {
        let Some(mut t) = Wintry::new() else { return };
        // On an edge there is none, of the box or of the gift.
        t.present("rest:bottom:1");
        t.w.present_command(Kind::Present, "open").unwrap();
        t.frame();
        assert_eq!(t.w.unwrapping_tiles().len(), 1);
        t.emptied();
        // In mid-air it is there from the first, under the opening and the
        // name, and is drawn first.
        t.w.present_command(Kind::Present, "gift:teddy-bear")
            .unwrap();
        t.present("rest:air:400,300:1");
        let look = t.w.gift.look[0];
        let was = t.w.present_shadow(&look).unwrap().0.1;
        t.w.present_command(Kind::Present, "open").unwrap();
        t.frame();
        let shadow = |t: &Wintry| {
            let tiles = t.w.unwrapping_tiles();
            assert!(tiles[0].1.size.y < 20.0, "{:?}", tiles[0].1);
            tiles[0].1
        };
        let is = shadow(&t);
        assert_eq!((is.center, is.size), (was.center, was.size));
        assert_eq!(is.opacity, was.opacity);
        let mut seen = 0;
        for _ in 0..26 {
            t.w.unwrapping_goes_by(Duration::from_millis(400));
            t.frame();
            let gone = t.w.gift.unwrapping_since();
            if gone >= Duration::from_millis(9_200) {
                break;
            }
            let is = shadow(&t);
            assert!(is.opacity > 0.65, "{gone:?}: {}", is.opacity);
            if gone < Duration::from_millis(2_200) {
                continue;
            }
            let [gift, name] = t.w.gifts_rest()[0];
            let top = is.center.y - is.size.y / 2.0;
            assert!(top >= name.1.y && top >= gift.1.y, "{gone:?}");
            assert_eq!(is.center.x, (gift.0.x + gift.1.x) / 2.0);
            seen += 1;
        }
        assert!(seen > 15, "{seen}");
        // It fades as the gift does, and nothing is left of either.
        t.w.present_command(Kind::Present, "send").unwrap();
        t.w.unwrapping_goes_by(Duration::ZERO);
        let began = Instant::now();
        let mut least = 1.0f32;
        while !t.w.unwrapping_tiles().is_empty() {
            assert!(began.elapsed() < Duration::from_secs(60), "it stays");
            least = least.min(t.w.unwrapping_tiles()[0].1.opacity);
            thread::sleep(Duration::from_millis(4));
            t.frame();
        }
        assert!(least < 0.6, "{least}");
        assert_eq!(t.w.describe_unwrapping(), "opened: none");
    }

    #[test]
    fn a_gift_opened_in_mid_air_comes_out_there_off_the_line_and_with_its_name_in_sight() {
        let Some(mut t) = Wintry::new() else { return };
        let view = Vec2::new(t.w.viewport.0 as f32, t.w.viewport.1 as f32);
        let within =
            |(from, to): &(Vec2, Vec2)| from.cmpge(Vec2::ZERO).all() && to.cmple(view).all();
        let mut lines = 0;
        for (x, y) in [
            (400, 300),
            (0, 0),
            (800, 0),
            (0, 600),
            (800, 600),
            (400, 0),
            (400, 600),
            (0, 300),
            (800, 300),
        ] {
            for (gift, typed) in [
                ("rocking-horse", None),
                ("bicycle", Some(-70.0)),
                ("teddy-bear", Some(-20.0)),
                ("guitar", Some(24.0)),
                ("snow-globe", Some(50.0)),
            ] {
                t.w.present_command(Kind::Present, &format!("gift:{gift}"))
                    .unwrap();
                t.present(&format!("rest:air:{x},{y}:{}", 1 + lines % 6));
                t.stood(ITS_OWN);
                // The line typed at is at one height or another about it.
                t.w.gift.ground.passing = Vec::new();
                let foot = all_of(&t)[0].to.1;
                let above = typed.map(|down| view.y - foot - down);
                let above = above.filter(|above| (17.0..view.y).contains(above));
                let line = above.map(|above| t.typed_at((above, above - 17.0)));
                t.click();
                let [gift, name] = t.w.gifts_rest()[0];
                assert!(within(&gift) && within(&name), "{x},{y}: {gift:?} {name:?}");
                if let Some(line) = line {
                    assert!(!share(&gift, &line) && !share(&name, &line), "{x},{y}");
                    lines += 1;
                }
                // Where it floated, and not off somewhere else.
                let middle = (gift.0 + gift.1) / 2.0;
                let off = middle - Vec2::new(t.w.mouse.x, foot - 40.0);
                assert!(off.length() < 150.0, "{x},{y}: {off:?}");
                t.emptied();
            }
        }
        assert!(lines > 25, "{lines}");
        // Beside others that float it is clear of them.
        t.w.present_command(Kind::Present, "gift:bicycle").unwrap();
        t.present("rest:air:300,300:1");
        t.w.present_command(Kind::Present, "add:air:360,300:2")
            .unwrap();
        t.w.present_command(Kind::Present, "add:air:360,250:3")
            .unwrap();
        t.frame();
        t.w.gift.ground.passing = Vec::new();
        t.w.present_command(Kind::Present, "open").unwrap();
        let [gift, name] = t.w.gifts_rest()[0];
        assert_eq!(t.w.gift.look.len(), 2);
        for other in all_of(&t) {
            let other = (Vec2::from(other.from), Vec2::from(other.to));
            assert!(!share(&gift, &other) && !share(&name, &other), "{other:?}");
        }
    }

    #[test]
    fn what_is_written_is_looked_at_only_as_one_leaves_the_sleigh_and_it_keeps_off_it() {
        let Some(mut t) = Wintry::new() else { return };
        writes(&mut t, &"every other line of this is empty\n\n".repeat(14));
        // A frame that has one to place looks the window over, and not at
        // the words.
        t.present("rest:air:600,300:1");
        assert!(t.w.gift.ground.words.is_empty());
        let landing = t.w.about_to_land(Kind::Present, Instant::now());
        assert!(landing.words.len() >= 6, "{:?}", landing.words);
        // They are where they are drawn: in the window, a row high, as wide
        // as they are long.
        let grid = t.w.slot(t.w.active.unwrap()).unwrap().session.grid();
        let window = landing.written[0];
        for words in &landing.words {
            assert_eq!(words.to.1 - words.from.1, grid.cell_h as f32);
            assert!(words.from.0 >= window.from.0 - 3.0 && words.from.1 >= window.from.1 - 3.0);
            assert!(words.to.0 <= window.to.0 + 3.0);
        }
        let wide = "every other line of this is empty".len() as f32 * grid.cell_w as f32;
        let long = landing.words.iter().map(|words| words.to.0 - words.from.0);
        assert_eq!(long.fold(0.0, f32::max), wide);
        // Let go over them, it goes on to where there are none; and so does
        // one that is caught.
        let clear = |t: &mut Wintry| {
            assert_eq!(t.w.gift.present.floating().count(), 1);
            // (Not watched any longer, it is where it was going.)
            t.w.set_window_visible(false);
            t.frame();
            t.w.set_window_visible(true);
            t.frame();
            assert!(t.w.gift.ground.words.is_empty());
            let lies = all_of(t)[0];
            assert!(!t.w.gift.look[0].over);
            let words = t.w.about_to_land(Kind::Present, Instant::now()).words;
            assert!(!words.iter().any(|words| meet(words, &lies)), "{lies:?}");
        };
        t.w.present_command(Kind::Present, "off").unwrap();
        t.w.present_command(Kind::Present, "fly:1:1:0.3:floats")
            .unwrap();
        let began = Instant::now();
        while !t.w.gift.present.lies() {
            assert!(began.elapsed() < Duration::from_secs(60), "it lets none go");
            t.frame();
        }
        clear(&mut t);
        let mut over_words = 0;
        for along in ["0.3", "0.4", "0.5", "0.6"] {
            t.w.present_command(Kind::Present, "off").unwrap();
            t.w.santa_command(&format!("at:{along}")).unwrap();
            t.w.santa.carry(santa::present::Drop {
                along: 0.0,
                design: 0,
                aim: Aim::FLOATS,
            });
            t.frame();
            let now = Instant::now();
            // (Where it would go if nobody looked at the words.)
            let leaving = t.w.santa.caught(now, t.w.viewport, t.w.scale).unwrap();
            let pixel = t.w.present_pixel().unwrap();
            let (home, _) = t.w.gift.ground.landing(&leaving, pixel).unwrap();
            let blind = t.w.gift.ground.place(home, 0.0, 0, pixel).unwrap();
            let words = t.w.about_to_land(Kind::Present, now).words;
            let there = Block {
                from: (blind.0 + 14.0, blind.1 + 16.0),
                to: (blind.0 + 74.0, blind.1 + 56.0),
            };
            over_words += usize::from(words.iter().any(|words| meet(words, &there)));
            assert!(t.w.catch_santa(now), "{along}");
            clear(&mut t);
        }
        assert!(over_words > 0);
        // It keeps off a gift that is out as well, and off its name.
        t.w.present_command(Kind::Present, "off").unwrap();
        t.present("rest:air:500,300:1");
        t.w.present_command(Kind::Present, "open").unwrap();
        let out = t.w.gifts_rest()[0];
        let landing = t.w.about_to_land(Kind::Present, Instant::now());
        for (from, to) in out {
            let (from, to) = (from.into(), to.into());
            assert!(landing.passing.contains(&Block { from, to }));
        }
    }

    #[test]
    fn neither_the_snow_nor_whoever_comes_by_takes_notice_of_one_that_floats() {
        let Some(mut t) = Wintry::new() else { return };
        t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
        t.resize();
        t.present("rest:air:500,300:1");
        t.w.present_command(Kind::Present, "add:1:2").unwrap();
        t.frame();
        let (floats, lies): (Vec<Look>, Vec<Look>) =
            t.w.gift.look.iter().partition(|look| look.floats());
        assert_eq!((floats.len(), lies.len()), (1, 1));
        // A bird, an owl and an elf keep clear of the one on the window, and
        // not of the other.
        let looks = t.w.gift.look.clone();
        let around = t.w.perch_survey(&[], &looks);
        assert!(around.ground.taken.contains(&lies[0].bounds()));
        assert!(!around.ground.taken.contains(&floats[0].bounds()));
        // Whoever comes along the bottom is told of neither.
        assert_eq!(
            t.w.presents_at_the_bottom(),
            [None; crate::runners::PRESENTS]
        );
        // With snow deep on the window's edge, one that lies there is on it,
        // and one that floats just there is where it was.
        t.w.drift_command("after:0").unwrap();
        for _ in 0..3 {
            t.frame();
        }
        let (edge, mut lifted) = (t.w.gift.ground.ledges[0], 0);
        for x in (edge.from as i32..edge.to as i32 - 90).step_by(20) {
            let look = Look {
                x: x as f32,
                y: edge.y - floats[0].size().1,
                ..floats[0]
            };
            assert_eq!(t.w.present_on_the_drift(Some(look)), Some(look));
            let home = edge.home;
            let lies = t.w.present_on_the_drift(Some(Look { home, ..look }));
            lifted += usize::from(lies.unwrap().y < look.y);
        }
        assert!(lifted > 0);
    }

    #[test]
    fn a_shadow_is_drawn_just_under_one_that_floats_and_under_no_other() {
        let Some(mut t) = Wintry::new() else { return };
        t.present("rest:bottom:1");
        let look = t.w.gift.look[0];
        assert!(look.shadow.is_none() && t.w.present_shadow(&look).is_none());
        t.present("rest:air:500,300:1");
        let look = t.w.gift.look[0];
        let ((_, shadow), over) = t.w.present_shadow(&look).unwrap();
        let ((_, present), present_over) = t.w.present_tile(Some(look)).unwrap();
        assert_eq!((over, present_over), (false, false));
        assert_eq!(shadow.center.x, present.center.x);
        let foot = look.bounds().to.1;
        assert!(shadow.center.y - shadow.size.y / 2.0 >= foot);
        assert!(shadow.center.y + shadow.size.y / 2.0 <= foot + 26.0);
        // First its shadow, and then it, over that.
        let is = |tile: &TileGpu, of: &TileGpu| std::ptr::eq(tile, of);
        let ((shadow, _), _) = t.w.present_shadow(&look).unwrap();
        let ((present, _), _) = t.w.present_tile(Some(look)).unwrap();
        let [under, over] = t.w.present_tiles(&[look]);
        assert_eq!((under.len(), over.len()), (2, 0));
        assert!(is(under[0].0, shadow) && is(under[1].0, present));
        // As it goes at the end of its time, its shadow goes with it.
        assert!(t.w.present_shadow(&look).unwrap().0.1.opacity > 0.8);
        let faint = Look {
            opacity: 0.25,
            ..look
        };
        assert!(t.w.present_shadow(&faint).unwrap().0.1.opacity <= 0.25);
    }

    #[test]
    fn one_that_floats_is_under_an_open_panel_all_the_way() {
        let Some(mut t) = Wintry::new() else { return };
        // On its way down it is where it is when it has stopped, under a panel
        // that is open and its shadow with it: it does not go behind the panel
        // all at once.
        for step in ["fall:0.3", "fall:0.9"] {
            t.w.survey_for_present();
            t.frame();
            t.w.present_command(Kind::Present, &format!("{step}:1:1:0.5:floats"))
                .unwrap();
            t.w.open_settings();
            t.frame();
            let look = t.w.gift.look[0];
            assert!(look.over && look.floats());
            let [under, over] = t.w.present_tiles(&[look]);
            assert!(over.is_empty() && !under.is_empty(), "{step}");
            t.w.apply_settings(crate::settings::Action::Close);
        }
        t.w.present_command(Kind::Present, "off").unwrap();
        t.present("rest:air:500,300:1");
        assert_eq!(t.w.present_tiles(&t.w.gift.look)[1].len(), 0);
        // One that falls to an edge is over it until it has landed.
        t.w.present_command(Kind::Present, "fall:0.5:1:1:0.5:lands")
            .unwrap();
        t.frame();
        let look = t.w.gift.look[0];
        assert!(look.over && !look.floats());
        assert_eq!(t.w.present_tiles(&[look])[1].len(), 1);
    }

    /// Claude asks something in that session, or has its answer.
    pub(in crate::workspace) fn asks(t: &mut Wintry, id: SessionId, asks: bool) {
        let payload = if asks {
            r#"{"hook_event_name":"Notification","notification_type":"permission_prompt"}"#
        } else {
            r#"{"hook_event_name":"PostToolUse","tool_name":"Bash"}"#
        };
        let event = crate::hooks::HookEvent::from_payload(id, payload.as_bytes()).unwrap();
        t.w.apply_hook(&event);
        assert_eq!(t.w.slot(id).unwrap().tracker.asking(), asks);
        t.frame();
    }

    fn block_of((from, to): (Vec2, Vec2)) -> Block {
        Block {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn a_question_that_comes_under_one_does_not_move_it_and_can_be_answered_or_uncovered() {
        let Some(mut t) = Wintry::new() else { return };
        let id = t.w.active.unwrap();
        // One floats over the middle of the window, one lies on its edge and
        // one at the bottom. They go up and down and stir, and are where they
        // are.
        t.present("rest:air:500,300:1");
        t.w.present_command(Kind::Present, "add:1:2").unwrap();
        t.w.present_command(Kind::Present, "add:bottom:4").unwrap();
        t.w.gift.present.calm();
        t.frame();
        let there = |t: &Wintry| -> Vec<(u64, f32, f32)> {
            let looks = t.w.gift.look.iter();
            looks
                .map(|look| {
                    let down = look.shadow.map_or(look.y, |shadow| shadow.at.1);
                    (look.of, look.x, down)
                })
                .collect()
        };
        let was = there(&t);
        assert_eq!(was.len(), 3);
        // Claude asks something, all over the window; the find bar opens; the
        // line typed at is wherever one of them is.
        asks(&mut t, id, true);
        let all = t.w.gift.ground.passing.clone();
        let float = all_of(&t)[0];
        assert!(all.iter().any(|asked| meet(asked, &float)));
        assert_eq!(there(&t), was);
        // The keyboard is the session's: what is typed goes there, with the
        // presents lying over the question.
        let key = KeyInput {
            key: Key::Digit1,
            mods: Mods::empty(),
            action: KeyAction::Press,
            text: Some("1".into()),
            unshifted: Some('1'),
            consumed_mods: Mods::empty(),
        };
        t.w.key(&key);
        t.w.key(&KeyInput {
            action: KeyAction::Release,
            ..key.clone()
        });
        let began = Instant::now();
        while t.w.slot(id).unwrap().session.text_cell("1").is_none() {
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "it was not typed"
            );
            thread::sleep(Duration::from_millis(5));
            t.frame();
        }
        assert_eq!(there(&t), was);
        // One click takes one off what is under it.
        t.stood(ITS_OWN);
        let middle = (Vec2::from(float.from) + Vec2::from(float.to)) / 2.0;
        t.w.mouse_move(middle.x, middle.y);
        t.click();
        t.frame();
        assert_eq!(there(&t), was[1..]);
        asks(&mut t, id, false);
        assert_eq!(there(&t), was[1..]);
        // One let go while there is a question keeps off it, as ever.
        t.w.present_command(Kind::Present, "off").unwrap();
        t.emptied();
        asks(&mut t, id, true);
        t.w.survey_for_present();
        t.frame();
        let landing = t.w.about_to_land(Kind::Present, Instant::now());
        let question = t.w.gift.ground.passing[0];
        assert!(landing.passing.contains(&question));
        t.w.present_command(Kind::Present, "fall:1:1:1:0.5:floats")
            .unwrap();
        t.frame();
        assert!(!meet(&question, &all_of(&t)[0]), "{:?}", all_of(&t));
    }

    #[test]
    fn what_the_app_opens_over_one_is_over_it_and_takes_the_click() {
        let Some(mut t) = Wintry::new() else { return };
        t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
        t.resize();
        t.frame();
        // The bar to find something with, opened where one floats.
        t.w.find_open();
        t.frame();
        let (_, bar) = t.w.find_params().unwrap();
        let middle = bar.center.truncate();
        t.w.find_close();
        t.frame();
        t.present(&format!("rest:air:{},{}:1", middle.x, middle.y + 20.0));
        t.stood(ITS_OWN);
        let was = t.w.gift.look[0];
        t.w.mouse_move(middle.x, middle.y);
        assert!(t.w.over_present());
        t.w.find_open();
        t.w.gift.present.calm();
        t.frame();
        // It is where it was, and the bar is over it: drawn after it, and the
        // pointer is on the bar.
        let look = t.w.gift.look[0];
        assert_eq!(look.x, was.x);
        let (_, bar) = t.w.find_params().unwrap();
        assert!(on_tile(middle, &bar));
        // (With none there, it is where it always was among the tiles.)
        for (presents, over) in [(vec![look], 1), (Vec::new(), 0)] {
            let tiles = vec![t.w.find_params().unwrap()];
            let [window, opened] = t.w.opened_apart(tiles, &presents);
            assert_eq!((window.len(), opened.len()), (1 - over, over));
        }
        t.w.mouse_move(middle.x, middle.y);
        assert!(!t.w.over_present());
        assert!(matches!(t.w.hover, Hover::Find(_)), "{:?}", t.w.hover);
        t.click();
        assert!(t.w.gift.present.lies() && !t.w.gift.look.is_empty());
        assert_eq!(t.w.describe_unwrapping(), "opened: none");
        // Beside the bar it is its own still.
        let bounds = t.w.gift.look[0].bounds();
        let beside = Vec2::new(middle.x, bounds.to.1 - 2.0);
        assert!(!on_tile(beside, &bar));
        t.w.mouse_move(beside.x, beside.y);
        assert!(t.w.over_present());
        // A gift that is out is under it as well, and takes no click there.
        t.click();
        t.w.unwrapping_goes_by(Duration::from_millis(3100));
        t.frame();
        let [gift, _] = t.w.gifts_rest()[0];
        let shared = (gift.0.max(bar.center.truncate() - bar.size / 2.0), gift.1);
        let point = shared.0 + Vec2::splat(2.0);
        if on_tile(point, &bar) && point.cmplt(gift.1).all() {
            t.w.mouse_move(point.x, point.y);
            assert!(!t.w.over_gift());
        }
    }

    #[test]
    fn a_gift_opened_over_a_question_has_its_name_right_under_it() {
        // (With the lowest gift there is, the highest, the widest and some
        // between: how much of it is on the question goes by that.)
        let sizes = |gift: usize| santa::gift::GIFTS[gift].size();
        let mut gifts: Vec<usize> = (0..santa::gift::GIFTS.len()).collect();
        gifts.sort_by_key(|gift| (sizes(*gift).1, sizes(*gift).0));
        gifts.dedup_by_key(|gift| sizes(*gift).1);
        let places = ["560,420", "900,80", "640,300"];
        for (at, gift) in places
            .iter()
            .flat_map(|at| gifts.iter().map(move |gift| (at, *gift)))
        {
            let Some(mut t) = Wintry::new() else { return };
            t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
            t.resize();
            let id = t.w.active.unwrap();
            let named = santa::gift::GIFTS[gift]
                .name
                .to_lowercase()
                .replace(' ', "-");
            t.w.present_command(Kind::Present, &format!("gift:{named}"))
                .unwrap();
            t.present(&format!("rest:air:{at}:1"));
            asks(&mut t, id, true);
            t.stood(ITS_OWN);
            t.click();
            t.frame();
            let [gift, name] = t.w.gifts_rest()[0];
            let asked = t.w.gift.ground.passing.iter();
            let on = |one: &Block| meet(one, &block_of(gift));
            assert!(asked.clone().any(on), "{at}: {gift:?}");
            // Beside the question it would be at the foot of the window.
            let (below, aside) = (name.0.y - gift.1.y, name.0.x - gift.1.x);
            assert!((0.0..40.0).contains(&below), "{at}: {gift:?} {name:?}");
            assert!(
                aside < 0.0 && name.1.x > gift.0.x,
                "{at}: {gift:?} {name:?}"
            );
        }
    }

    #[test]
    fn a_click_on_the_notice_that_holds_typing_back_is_not_the_presents_under_it() {
        let Some(mut t) = Wintry::new() else { return };
        t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
        t.resize();
        t.frame();
        t.w.options.config.billing_guard = true;
        let id = t.w.active.unwrap();
        let hears = |t: &mut Wintry, auth: &str| {
            let payload = format!(r#"{{"hook_event_name":"StatusLine","auth":"{auth}"}}"#);
            let event = crate::hooks::HookEvent::from_payload(id, payload.as_bytes()).unwrap();
            t.w.apply_hook(&event);
            t.frame();
        };
        let face = |t: &Wintry| {
            let slot = t.w.slot(id).unwrap();
            let guard = t.w.guard_pane_params(slot, t.w.shown_pose(slot)?)?;
            Some((guard.face.center.truncate(), guard.face.size))
        };
        hears(&mut t, "api_key");
        let (middle, size) = face(&t).expect("typing is held back");
        assert!(t.w.accept_guard(id));
        t.frame();
        assert!(face(&t).is_none());
        // One floats near the notice's top edge, clear of its button.
        let at = Vec2::new(middle.x - size.x / 4.0, middle.y - size.y / 2.0 + 50.0);
        t.present(&format!("rest:air:{},{}:1", at.x, at.y));
        t.stood(ITS_OWN);
        let float = all_of(&t)[0];
        let on = (Vec2::from(float.from) + Vec2::from(float.to)) / 2.0;
        t.w.mouse_move(on.x, on.y);
        assert!(t.w.over_present());
        // The notice comes up over it.
        t.w.slot_mut(id).unwrap().guard = Default::default();
        t.frame();
        let (middle, size) = face(&t).expect("typing is held back");
        assert!((on - middle).abs().cmplt(size / 2.0).all());
        t.w.mouse_move(on.x, on.y);
        assert!(!t.w.over_present());
        t.click();
        t.frame();
        assert_eq!(all_of(&t).len(), 1);
        assert_eq!(t.w.describe_unwrapping(), "opened: none");
    }

    #[test]
    fn where_a_link_goes_is_told_over_a_present_that_lies_there() {
        let Some(mut t) = Wintry::new() else { return };
        t.present("rest:air:500,300:1");
        // (What is typed at its program comes back, as links.)
        let link = "\u{1b}]8;;https://example.com/a/page\u{1b}\\a page of words\u{1b}]8;;\u{1b}\\ ";
        let id = t.w.active.unwrap();
        let lines = (link.repeat(3) + "\n").repeat(40);
        let mut typed = t.types(id, &lines);
        let middle = t.w.active_pose();
        let began = Instant::now();
        let mut row = 0.0;
        while t.w.link_note_params().is_none() {
            assert!(began.elapsed() < Duration::from_secs(60), "no link there");
            if typed.elapsed() > Duration::from_secs(1) {
                typed = t.types(id, &lines);
            }
            row = (row + 7.0) % 90.0;
            t.w.mouse_move(middle.x - 60.0 + row, middle.y + 60.0 + row);
            thread::sleep(Duration::from_millis(5));
            t.frame();
        }
        let look = t.w.gift.look[0];
        let (note, params) = t.w.link_note_params().unwrap();
        let [window, opened] = t.w.opened_apart(vec![(&note.tile, params)], &[look]);
        assert_eq!((window.len(), opened.len()), (0, 1));
    }

    #[test]
    fn one_let_go_keeps_off_a_bird_that_sits_there_and_off_the_snowman() {
        let Some(mut t) = Wintry::new() else { return };
        t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
        t.resize();
        t.frame();
        t.w.snowman_command("finished").unwrap();
        t.w.survey_for_perch();
        t.frame();
        t.w.perch_command("robin:3").unwrap();
        t.frame();
        t.w.perch_command("at:0.5").unwrap();
        t.w.survey_for_present();
        t.frame();
        let now = Instant::now();
        let bird = t.w.perches.sits(now, t.w.scale);
        assert_eq!(bird.len(), 1, "it sits");
        let snowman = t.w.snowman_block().expect("he stands");
        let landing = t.w.about_to_land(Kind::Present, now);
        for there in [bird[0], snowman] {
            assert!(landing.passing.contains(&there), "{there:?}");
        }
        // It does not come to rest there, floating or not; nor is one that is
        // there already in their way.
        for home in [
            landing.air((snowman.from.0 + 20.0, 700.0), 0, 2).unwrap(),
            Home::Floor,
        ] {
            assert!(landing.place(home, 1.0, 0, 2).is_some());
        }
        let leaving = |x: f32, floats: bool| Leaving {
            design: 0,
            from: (x, 640.0),
            sleigh: 3,
            at: now,
            sure: true,
            aim: Aim {
                floats,
                ..Aim::LANDS
            },
        };
        for x in (0..1300).step_by(50) {
            for floats in [true, false] {
                let (home, share) = landing.landing(&leaving(x as f32, floats), 2).unwrap();
                let mut present = Present::default();
                present.rest(now, WALL, 0, home, share);
                let look = present.look(now, WALL, &landing, Some(2), 1.0).unwrap();
                for there in [bird[0], snowman] {
                    let least = Block {
                        from: (there.from.0, there.from.1 + 3.0),
                        to: (there.to.0, there.to.1 - 3.0),
                    };
                    assert!(!meet(&least, &look.bounds()), "{x} {floats}: {look:?}");
                }
            }
        }
    }

    #[test]
    fn the_words_of_both_windows_are_looked_at_and_just_where_they_are_drawn() {
        let Some(mut t) = Wintry::new() else { return };
        t.w.set_viewport((1300, 800), 1.0, 28.0).unwrap();
        t.resize();
        let first = t.w.active.unwrap();
        writes(&mut t, "in the first window\n");
        let second = another(&mut t);
        writes(&mut t, "and in the second one\n");
        t.w.activate(first);
        t.w.toggle_split();
        // (The second grows out of its preview: once it has.)
        let began = Instant::now();
        let up = |t: &Wintry, id: SessionId| t.w.shown_pose(t.w.slot(id).unwrap()).is_some();
        while !(up(&t, first) && up(&t, second)) {
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "they do not come up"
            );
            thread::sleep(Duration::from_millis(5));
            t.frame();
        }
        t.w.survey_for_present();
        t.frame();
        let landing = t.w.about_to_land(Kind::Present, Instant::now());
        assert_eq!(landing.written.len(), 2);
        for id in [first, second] {
            let slot = t.w.slot(id).unwrap();
            let pose = t.w.shown_pose(slot).unwrap();
            let window = block(&t.w.tile_params(slot, pose, true));
            let inside = |words: &&Block| meet(words, &window);
            assert!(landing.words.iter().any(|words| inside(&words)), "{id}");
        }
        // Where the first rows are kept clear for a line above the terminal,
        // the words are so much lower.
        let slot = t.w.slot_mut(first).unwrap();
        let grid = slot.session.grid();
        let corner = Vec2::new(100.0, 50.0);
        let high = |slot: &Slot| -> f32 {
            let words = words_in(slot, corner).map(|words| words.from.1);
            words.fold(f32::MAX, f32::min)
        };
        let was = high(slot);
        slot.session.resize(grid.with_clear_rows(2));
        assert_eq!(slot.session.grid().top, 2 * grid.cell_h);
        let is = high(slot);
        assert_eq!(is, was + 2.0 * grid.cell_h as f32);
    }

    #[test]
    fn made_smaller_and_larger_again_the_window_has_its_presents_where_they_were() {
        let Some(mut t) = Wintry::new() else { return };
        let sized = |t: &mut Wintry, size: (u32, u32)| {
            t.w.set_viewport(size, 2.0, 56.0).unwrap();
            t.resize();
            for slot in &mut t.w.slots {
                slot.snap();
            }
            t.frame();
            t.frame();
        };
        sized(&mut t, (2600, 1600));
        t.present("rest:air:900,400:1");
        t.w.present_command(Kind::Present, "add:air:980,400:2")
            .unwrap();
        t.w.present_command(Kind::Present, "add:air:900,480:3")
            .unwrap();
        t.w.present_command(Kind::Present, "add:1:4").unwrap();
        t.w.present_command(Kind::Present, "add:1:5").unwrap();
        t.w.gift.present.calm();
        t.frame();
        let there = |t: &Wintry| -> Vec<(u64, f32, f32)> {
            let looks = t.w.gift.look.iter();
            looks
                .map(|look| (look.of, look.x, look.shadow.map_or(look.y, |one| one.at.1)))
                .collect()
        };
        let was = there(&t);
        assert_eq!(was.len(), 5);
        for size in [(1280, 840), (1900, 1100), (1280, 840)] {
            sized(&mut t, size);
            let all = all_of(&t);
            for (index, one) in all.iter().enumerate() {
                assert!(one.from.0 >= 0.0 && one.to.0 <= size.0 as f32, "{one:?}");
                assert!(
                    !all[..index].iter().any(|other| meet(one, other)),
                    "{all:?}"
                );
            }
        }
        sized(&mut t, (2600, 1600));
        assert_eq!(there(&t), was);
    }

    #[test]
    fn a_step_that_gives_what_is_no_number_is_told_so() {
        // How much older, how far through its fall, how far along the
        // way: each has to be a number, and one the step can take.
        assert_eq!(
            present_number("how much older", "5", 0.0, 1e6).ok(),
            Some(5.0)
        );
        assert_eq!(present_number("how far", "0.25", 0.0, 1.0).ok(), Some(0.25));
        for (text, from, to) in [
            ("-5", 0.0, 1e6),
            ("NaN", 0.0, 1.0),
            ("nan", 0.0, 1e6),
            ("inf", 0.0, 1e6),
            ("-inf", -1e6, 1e6),
            ("1e30", 0.0, 1e6),
            ("1.5", 0.0, 1.0),
            ("soon", 0.0, 1.0),
            ("", 0.0, 1.0),
        ] {
            let said = present_number("how far", text, from, to);
            let said = said.err().map(|err| err.to_string());
            assert!(
                said.as_ref().is_some_and(|said| said.contains("how far")),
                "{text:?}: {said:?}"
            );
        }
        // What is taken makes a length of time without more ado.
        let secs = present_number("how much older", "1e6", 0.0, 1e6).unwrap();
        assert_eq!(
            Duration::from_secs_f32(secs),
            Duration::from_secs(1_000_000)
        );
    }

    #[test]
    fn of_a_title_above_a_window_only_what_is_written_is_kept_clear() {
        let text = titled("fixing the checkout");
        // A title's tile is as wide as its window has room for: here a
        // hundred cells of fifteen pixels, starting at 410.
        let (cols, cell) = (100usize, 15.0f32);
        let tile = Block {
            from: (410.0, 74.0),
            to: (410.0 + cols as f32 * cell, 104.0),
        };
        let blocks = written_in(&text, cols, tile);
        let written: Vec<usize> = label_rows(&text, cols, false)[0]
            .iter()
            .map(|cell| usize::from(cell.x))
            .collect();
        assert!(written.len() > 20 && blocks.len() >= 2, "{blocks:?}");
        // Every cell that has something in it is in one of them, each is
        // as high as the tile and within it, and they come one after
        // another without meeting.
        for x in &written {
            let (from, to) = (410.0 + *x as f32 * cell, 410.0 + (*x + 1) as f32 * cell);
            let holds = |block: &Block| block.from.0 <= from && to <= block.to.0;
            assert!(blocks.iter().any(holds), "cell {x}");
        }
        for block in &blocks {
            assert_eq!((block.from.1, block.to.1), (74.0, 104.0));
            assert!(block.from.0 >= tile.from.0 && block.to.0 <= tile.to.0);
        }
        for pair in blocks.windows(2) {
            assert!(pair[0].to.0 < pair[1].from.0, "{pair:?}");
        }
        // No more than what is written: they are as wide, all told, as
        // the cells written in.
        let wide: f32 = blocks.iter().map(|block| block.to.0 - block.from.0).sum();
        assert_eq!(wide, written.len() as f32 * cell);
        // The name and title are at the left and the model at the right:
        // between them is the room a present has on that window's edge,
        // and it lands there, not on the words.
        let gap = blocks.windows(2).map(|pair| pair[1].from.0 - pair[0].to.0);
        let gap = gap.fold(0.0, f32::max);
        assert!(gap > 40.0 * cell, "{gap}");
        let edge = Ledge {
            home: Home::Window(1),
            y: 118.0,
            from: 420.0,
            to: tile.to.0,
        };
        let ground = Ground {
            ledges: vec![edge],
            lain_on: blocks.clone(),
            sessions: vec![1],
            ..Ground::default()
        };
        for x in [800.0, 1000.0, 1300.0, 1500.0] {
            let (_, look, _) = let_go_for(&ground, x).unwrap();
            let lies = look.bounds();
            assert!(
                !blocks.iter().any(|block| meet(block, &lies)),
                "{x}: {lies:?}"
            );
        }
        // Were the whole tile counted, every place would be as good as the
        // next, and it would lie on the words where it came down on them.
        let ground = Ground {
            lain_on: vec![tile],
            ..ground
        };
        let (_, look, _) = let_go_for(&ground, 500.0).unwrap();
        assert!(blocks.iter().any(|block| meet(block, &look.bounds())));
        // A title that fills its tile leaves none either.
        let blocks = written_in(&titled(&"a".repeat(200)), cols, tile);
        let gap = blocks.windows(2).map(|pair| pair[1].from.0 - pair[0].to.0);
        assert!(gap.fold(0.0, f32::max) < 120.0);
    }
}
