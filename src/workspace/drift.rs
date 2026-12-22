//! The settled snow and the plow, as the window keeps and draws them: a
//! picture for the drift along the bottom and one for each place a
//! session's window can be up in, and the plow's while it crosses. They
//! are drawn over all that stands in the window, so that no window's
//! shadow lies on the snow, and under a panel that is open; and they keep
//! out of the way of what stands there by themselves: no column of a
//! drift meets it, and the plow is not drawn where it would.
//!
//! But some things a storm's snow passes behind, and those are drawn
//! over it: at the foot of the window the button under the stack and the
//! tag under the focused window, and over a window its title and the tags
//! beside that. Nothing of the snow shows through them: a tag has a face
//! of its own; the button, which is nearly all see-through, has a plate
//! put behind it of the colour of the bare window; and so has each run
//! of words in a title, as much of one as the snow has come up behind
//! the words, and all of that in the frame the words are drawn in: words
//! are never on bare snow. Only a plate whose words have gone goes over
//! a few frames, the snow coming up from under it.
//! And what is on its way across the window goes by in front
//! of the bank, which lies as if it were not there: snow does not move
//! because a window flies past. How the frame's tiles are put in order
//! for all that is said at `settled_over`. None of it is anything but
//! pictures: what a click on a button does is found as it ever was, and
//! the snow is in no one's way.
//!
//! Nothing here asks for a frame but a crossing plow, and that only when
//! it has moved, and a plate while it is going, which is over in an
//! eighth of a second. The drift changes slowly: it is looked at on the frames
//! the falling snow has drawn, and of its pictures only the columns that
//! have changed are made again.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
};

use super::*;
use crate::{
    pet,
    snow::{drift, plow},
};

/// What a stretch of drift is drawn from: where it lies, how deep the
/// snow is there, and what there is near it in the window.
#[derive(Debug, PartialEq)]
struct Asked {
    lie: drift::Lie,
    /// How much snow lies in the columns the plow has cleared, and in
    /// the rest; and how many columns, from the left, it has cleared.
    /// (Only along the bottom is there any difference.)
    lying: (f64, f64),
    cleared: usize,
    near: Vec<snow::Patch>,
    /// The columns snowballs have rolled over, and how much snow lies in
    /// each of their tracks (see `runners::Track`): where less than the
    /// rest has, that is what lies there.
    tracks: Vec<(Range<usize>, f64)>,
}

impl Asked {
    /// How much snow lies at a column.
    fn lying(&self, index: usize) -> f64 {
        let lying = if index < self.cleared {
            self.lying.0
        } else {
            self.lying.1
        };
        (self.tracks.iter())
            .filter(|(columns, _)| columns.contains(&index))
            .fold(lying, |lying, (_, track)| lying.min(*track))
    }
}

/// The columns where two askings' tracks differ, all within one range:
/// where only the ends of the tracks have moved (a snowball rolls on),
/// the columns between where each end was and is; otherwise all of the
/// columns of every track in either. None where they are the same.
fn tracks_moved(was: &[(Range<usize>, f64)], is: &[(Range<usize>, f64)]) -> Option<Range<usize>> {
    let spans: Vec<Range<usize>> =
        if was.len() == is.len() && was.iter().zip(is).all(|((_, a), (_, b))| a == b) {
            (was.iter().zip(is))
                .flat_map(|((a, _), (b, _))| {
                    [
                        a.start.min(b.start)..a.start.max(b.start),
                        a.end.min(b.end)..a.end.max(b.end),
                    ]
                })
                .collect()
        } else {
            was.iter()
                .chain(is)
                .map(|(columns, _)| columns.clone())
                .collect()
        };
    spans
        .into_iter()
        .filter(|span| !span.is_empty())
        .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
}

/// What is in a stretch's picture now: what it was last drawn from, and
/// how high each column came out, in whole pixels and as it stands (see
/// `Lie::stands`). A new picture has nothing in it.
#[derive(Default)]
struct Drawn {
    asked: Option<Asked>,
    heights: Vec<u8>,
    stands: Vec<f32>,
}

impl Drawn {
    /// Take in what is asked for now, and say which columns of the
    /// picture are to be made again: none if no column has changed. Where
    /// only the plow has moved on, only the columns it has passed are
    /// worked out at all; and of the picture, the columns that changed
    /// and the one either side of them, whose colours go by theirs.
    fn ask(&mut self, asked: Asked) -> Option<Range<usize>> {
        if self.asked.as_ref() == Some(&asked) {
            return None;
        }
        let columns = asked.lie.columns;
        self.heights.resize(columns, 0);
        self.stands.resize(columns, 0.0);
        let again = match &self.asked {
            Some(was)
                if (was.lie, was.lying) == (asked.lie, asked.lying) && was.near == asked.near =>
            {
                let cleared = was.cleared.min(asked.cleared)..was.cleared.max(asked.cleared);
                match tracks_moved(&was.tracks, &asked.tracks) {
                    Some(moved) if cleared.is_empty() => moved,
                    Some(moved) => cleared.start.min(moved.start)..cleared.end.max(moved.end),
                    None => cleared,
                }
            }
            _ => 0..columns,
        };
        let mut changed: Option<(usize, usize)> = None;
        for index in again.start..again.end.min(columns) {
            let stands = asked.lie.stands(index, asked.lying(index), &asked.near);
            let high = drift::height(stands);
            self.stands[index] = stands as f32;
            if self.heights[index] != high {
                self.heights[index] = high;
                changed = Some((changed.map_or(index, |(first, _)| first), index));
            }
        }
        self.asked = Some(asked);
        changed.map(|(first, last)| first.saturating_sub(1)..(last + 2).min(columns))
    }

    /// Whether nothing lies anywhere in it.
    fn bare(&self) -> bool {
        self.heights.iter().all(|high| *high == 0)
    }

    /// The columns of it any of which is between two places across the
    /// window, lying as `lie` says.
    fn between(lie: &drift::Lie, from: f32, to: f32, columns: usize) -> Range<usize> {
        let pixel = lie.pixel as f32;
        let first = ((from - lie.left) / pixel).floor().max(0.0) as usize;
        let last = ((to - lie.left) / pixel).ceil().max(0.0) as usize;
        first.min(columns)..last.min(columns)
    }

    /// How high the snow stands between two places across the window at
    /// its highest there, in pixels of the screen and parts of one: what
    /// follows the snow little by little goes by this.
    fn risen(&self, lie: &drift::Lie, from: f32, to: f32) -> f32 {
        let stands = &self.stands[Self::between(lie, from, to, self.stands.len())];
        stands.iter().copied().fold(0.0, f32::max) * lie.pixel as f32
    }

    /// How high it is drawn between two places across the window at its
    /// highest there, in pixels of the screen.
    fn high(&self, lie: &drift::Lie, from: f32, to: f32) -> f32 {
        let heights = &self.heights[Self::between(lie, from, to, self.heights.len())];
        (u32::from(heights.iter().copied().max().unwrap_or(0)) * lie.pixel) as f32
    }

    /// How high its highest column is, and how many of its columns have
    /// any snow.
    fn shown(&self) -> (u8, usize) {
        (
            self.heights.iter().copied().max().unwrap_or(0),
            self.heights.iter().filter(|high| **high > 0).count(),
        )
    }
}

/// One stretch of drift as it is drawn: a tile, its texture, and what is
/// in the texture now.
struct Stretch {
    sprite: TileGpu,
    pixels: wgpu::Texture,
    /// (A frame only looks at what there is to draw, so this is behind a
    /// cell: the picture is put right in passing.)
    drawn: RefCell<Drawn>,
}

impl Stretch {
    fn new(scene: &Scene, gpu: &Gpu, lie: &drift::Lie) -> Self {
        let (sprite, pixels) = scene.create_pixels(gpu, lie.columns as u32, lie.deepest as u32);
        Self {
            sprite,
            pixels,
            drawn: RefCell::default(),
        }
    }

    /// Whether its picture is the size a drift lying so needs.
    fn fits(&self, lie: &drift::Lie) -> bool {
        (self.pixels.width(), self.pixels.height()) == (lie.columns as u32, lie.deepest as u32)
    }

    /// The tile to draw for what is asked, the columns of its picture
    /// that have changed made again; nothing if nothing lies there.
    /// `written` counts what is put into pictures.
    fn tile(
        &self,
        gpu: &Gpu,
        asked: Asked,
        written: &Cell<Written>,
    ) -> Option<(&TileGpu, TileParams)> {
        let lie = asked.lie;
        let mut drawn = self.drawn.borrow_mut();
        if let Some(columns) = drawn.ask(asked) {
            let rgba = drift::picture(&drawn.heights, lie.deepest, lie.which, columns.clone());
            let size = wgpu::Extent3d {
                width: columns.len() as u32,
                height: lie.deepest as u32,
                depth_or_array_layers: 1,
            };
            let mut into = self.pixels.as_image_copy();
            into.origin.x = columns.start as u32;
            gpu.write_texture(
                into,
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 4),
                    rows_per_image: None,
                },
                size,
            );
            written.set(written.get().and(rgba.len()));
        }
        let ((left, top), (wide, high)) = lie.place();
        let size = Vec2::new(wide, high);
        let center = Vec2::new(left, top) + size / 2.0;
        (!drawn.bare()).then(|| (&self.sprite, TileParams::plain(center.extend(0.0), size)))
    }
}

/// How much has been put into the pictures of the drift and the plow
/// since the app began: how many times, and how many bytes in all. For
/// diagnostics: it is what the settled snow costs to keep drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Written {
    times: u32,
    bytes: u64,
}

impl Written {
    fn and(self, bytes: usize) -> Written {
        Written {
            times: self.times + 1,
            bytes: self.bytes + bytes as u64,
        }
    }
}

/// The plow's picture: a tile, and which frame is in its texture now.
struct PlowView {
    sprite: TileGpu,
    pixels: wgpu::Texture,
    drawn: Option<usize>,
}

/// The settled snow and the plow, as the window keeps them. There is
/// nothing of either while it does not snow.
#[derive(Default)]
pub(super) struct Settling {
    /// Whether it snows, in a window that can be seen: as of the last
    /// frame.
    falling: bool,
    /// How much lies, as last worked out, and since when the bottom has
    /// lain.
    settled: drift::Settled,
    lies: drift::Lies,
    cleared: Option<plow::Cleared>,
    /// The pictures: of the drift along the bottom, and one for each
    /// place a session's window can be up in; and in which of the places
    /// the last frame drew one.
    bottom: Option<Stretch>,
    windows: Vec<Stretch>,
    shown: Cell<[bool; 2]>,
    plow: plow::Plow,
    plow_view: Option<PlowView>,
    /// Where the plow is this frame, if it is crossing.
    plow_look: Option<plow::Look>,
    /// The plate behind the button under the stack, where the bank has
    /// come up behind it; and those under the words over a window that
    /// the snow has come up behind.
    plate: Option<TileGpu>,
    /// (As many tiles as there have been plates at one time: there is no
    /// most that there can be.)
    plates: Vec<TileGpu>,
    /// The plates under the words over the window in each place; and
    /// when they were last put.
    titled: RefCell<[Plates; 2]>,
    eased: Cell<Option<Instant>>,
    written: Cell<Written>,
}

impl Settling {
    /// Have no pictures: there is nothing to draw.
    fn put_away(&mut self) {
        self.bottom = None;
        self.windows.clear();
        self.plow_view = None;
        self.plow_look = None;
        self.plate = None;
        self.plates.clear();
        *self.titled.get_mut() = Default::default();
        self.eased.set(None);
        self.shown.set([false; 2]);
    }

    /// Let the plow's time pass and see how much snow lies now. `band` is
    /// what the plow has to drive in, and is none while it does not snow
    /// or the window cannot be seen: then nothing is worked out and
    /// nothing kept to draw, and a plow that was crossing is over.
    ///
    /// Returns when the window is to be drawn again for any of this,
    /// which is only while the plow is crossing: when it has moved.
    /// `turns` says when a plow that has fallen due may set out.
    fn tend_in_turn(
        &mut self,
        now: Instant,
        wall: Option<f64>,
        clock: &snow::Clock,
        band: Option<plow::Band>,
        turns: &mut crate::turns::Turns,
    ) -> Option<Instant> {
        let next = self.plow.tend_in_turn(now, wall, clock, band, turns);
        self.falling = band.is_some();
        let Some(band) = band else {
            self.put_away();
            return None;
        };
        let cleared = self.plow.cleared(clock);
        self.lies = self.settled.lies(clock, cleared.since, cleared.before);
        self.cleared = Some(cleared);
        self.plow_look = self.plow.look(now, band);
        next
    }

    /// Let time pass with nothing else to take turns with.
    #[cfg(test)]
    fn tend(
        &mut self,
        now: Instant,
        wall: Option<f64>,
        clock: &snow::Clock,
        band: Option<plow::Band>,
    ) -> Option<Instant> {
        self.tend_in_turn(now, wall, clock, band, &mut Default::default())
    }

    /// Whether the plow is driving across now, as of the last frame.
    pub(super) fn plowing(&self) -> bool {
        self.plow_look.is_some()
    }

    /// The plow, as the queue asks about it.
    pub(super) fn plow(&self) -> &plow::Plow {
        &self.plow
    }

    /// Where among what `Workspace::settled_over` gave the bank along the
    /// bottom ends: what stands on the bottom in front of the bank goes
    /// there, under all that comes after it (what the bank passes behind,
    /// the plow). At the start, where no bank is drawn.
    pub(super) fn after_the_bank(&self, settled: &[(&TileGpu, TileParams)]) -> usize {
        let bank = self.bottom.as_ref().and_then(|stretch| {
            (settled.iter()).position(|(tile, _)| std::ptr::eq(*tile, &stretch.sprite))
        });
        bank.map_or(0, |at| at + 1)
    }

    /// How far across the window the plow has cleared the bottom, of a
    /// window so many pixels wide.
    fn reach(&self, width: u32) -> f32 {
        match self.cleared {
            // (All of it: wherever the last column ends.)
            Some(cleared) if cleared.reach < 1.0 => cleared.reach * width as f32,
            _ => f32::MAX,
        }
    }
}

/// Why the plow cannot drive now, if it cannot: the first of these that
/// is so. It goes by the snow, so it stops where the snow does.
fn plow_stopped(season: bool, snow: bool, seen: bool) -> Option<&'static str> {
    if !season {
        Some("it is not the season")
    } else if !snow {
        Some("Snow is off")
    } else if !seen {
        Some("the window cannot be seen")
    } else {
        None
    }
}

/// The part of the window a tile is drawn in, whatever it is a tile of:
/// what the settled snow keeps out of the way of. None if nothing of it
/// is drawn. (Of a window on its way in or out, set back from the
/// screen, it is all that the window covers.)
pub(super) fn stands(viewport: (u32, u32), p: &TileParams) -> Option<snow::Patch> {
    if p.opacity <= 0.0 {
        return None;
    }
    let (from, to) = if p.center.z == 0.0 {
        let (center, half) = (Vec2::new(p.center.x, p.center.y), p.size / 2.0);
        (center - half, center + half)
    } else {
        let corners = Scene::corners(viewport, p);
        let first = (corners[0], corners[0]);
        (corners.iter()).fold(first, |(from, to), at| (from.min(*at), to.max(*at)))
    };
    let (top, bottom) = p.clip.unwrap_or((f32::MIN, f32::MAX));
    let (top, bottom) = (from.y.max(top), to.y.min(bottom));
    (to.x > from.x && bottom > top).then_some(snow::Patch {
        from: (from.x, top),
        to: (to.x, bottom),
    })
}

/// A tile as a frame draws it.
type Tile<'a> = (&'a TileGpu, TileParams);
/// A run of rows of the frame, from one to just short of another.
type Rows = (f32, f32);

/// How far up the row over a window, in which its title is, a storm's
/// snow may come: two thirds of it.
const RISES: f32 = 2.0 / 3.0;
/// How many cells with nothing in them there may be between words that
/// are on one plate: the two a title's line leaves round a mark in it, so
/// that no mound of snow stands in a gap a letter or two wide. More than
/// that parts them, and the snow shows between.
const APART: usize = 2;
/// How long the snow takes to come up where a plate's words have gone, in
/// milliseconds: a few frames, so that it is not there all at once. (A
/// plate with words on it never waits: see `laid`.)
const PLATE_GOES: f32 = 120.0;
/// The most of that time one frame counts for: a frame that comes after
/// a long wait is no reason for the snow to be there all at once.
const PLATE_STEP: f32 = 34.0;
/// How soon the next frame is asked for while a plate is going.
const PLATE_FRAME: Duration = Duration::from_millis(16);
/// A plate under a run of words is all there once the snow has come this
/// far up behind the words, measured in the height of their line: before
/// it is behind any letter but a tail.
const PLATED: f32 = 0.2;
/// How far the plate under the button under the stack goes past the
/// button's own edge, in pixels of the screen: so that the edge, which is
/// faint and soft, is on the plate all round and not half on the snow.
const PLATE_EDGE: f32 = 1.0;

/// What a tile of the frame is to a stretch of drift.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// It stands where it is, and the drift keeps clear of it: no column
    /// under it comes up to it.
    Stands,
    /// It is on its way somewhere, or in somebody's hand: a window going
    /// into the stack or coming out of it, a preview being dragged. The
    /// drift lies as if it were not there. Snow does not move because a
    /// window flies past.
    Passes,
    /// The drift passes behind it: a button with a face, or words that
    /// are given a plate. But it never tops it. No column behind it comes
    /// higher than `brow` pixels of the screen under its upper edge, where
    /// a button's corners have done rounding: so that no crumb of snow
    /// shows over it or in the round of a corner.
    Hides { brow: f32 },
}

/// What a stretch of drift keeps clear of, of all that stands in the
/// window (none for a tile of which nothing is drawn), each being to the
/// drift what `roles` says: all of what stands, nothing of what passes,
/// and of what it passes behind only the upper edge, as far down as the
/// brow.
fn kept_clear(stood: &[Option<snow::Patch>], roles: &[Role]) -> Vec<snow::Patch> {
    let clear = |(patch, role): (&Option<snow::Patch>, &Role)| {
        let patch = (*patch)?;
        match *role {
            Role::Stands => Some(patch),
            Role::Passes => None,
            Role::Hides { brow } => Some(snow::Patch {
                from: patch.from,
                to: (patch.to.0, (patch.from.1 + brow.max(0.0)).min(patch.to.1)),
            }),
        }
    };
    stood.iter().zip(roles).filter_map(clear).collect()
}

/// The rows a tile is drawn in, when it is kept to `clip` (to all of a
/// window `height` high if to none), as two parts: what of them is
/// outside a band of the window, and what is in it. The band is at the
/// top of the window or at the bottom: so each part is one run of rows,
/// and the two have no row in common and are all of the rows between
/// them. (A part with nothing in it begins where it ends.)
fn parted(clip: Option<(f32, f32)>, band: (f32, f32), height: f32) -> ((f32, f32), (f32, f32)) {
    let whole = |row: f32| row.round().clamp(0.0, height);
    let (top, bottom) = clip.unwrap_or((0.0, height));
    let (top, bottom) = (whole(top), whole(bottom).max(whole(top)));
    let (from, to) = (whole(band.0), whole(band.1));
    let within = (top.max(from), bottom.min(to));
    let within = (within.0, within.1.max(within.0));
    let outside = if from <= 0.0 {
        (top.max(to).min(bottom), bottom)
    } else {
        (top, bottom.min(from).max(top))
    };
    (outside, within)
}

/// The rows of a tile that are drawn again over the bank along the
/// bottom, which can be in the rows of `band`, and the two runs of rows
/// the tile is kept to where it was: those over the band, and those under
/// what is drawn again. None if nothing of it is drawn again.
///
/// What is drawn again is the tile itself where it is in the band, and
/// not what it throws round itself: `body` is how far down the tile
/// itself comes if it has a shadow or a glow, and those stay under the
/// snow below it, as a window's at rest do. (A window whose lower edge is
/// over the band has nothing drawn again: its shadow lies under the bank
/// as it ever did, and does not come and go on the snow as the window
/// lands.)
fn drawn_over(
    clip: Option<(f32, f32)>,
    body: Option<f32>,
    band: (f32, f32),
    height: f32,
) -> Option<([Rows; 2], Rows)> {
    let (outside, within) = parted(clip, band, height);
    let foot = body.map_or(within.1, |body| body.ceil().clamp(within.0, within.1));
    let (over, under) = ((within.0, foot), (foot, within.1));
    (over.1 > over.0).then_some(([outside, under], over))
}

/// Whether two tiles are drawn alike in all but the rows they are kept
/// to. A tile's look is written once for a frame, the last one given: one
/// that is in a frame twice is drawn both times as the second says.
fn same_look(a: &TileParams, b: &TileParams) -> bool {
    a.center == b.center
        && a.size == b.size
        && a.radius == b.radius
        && a.border_color == b.border_color
        && a.border_width == b.border_width
        && a.glow_color == b.glow_color
        && a.glow_radius == b.glow_radius
        && a.opacity == b.opacity
        && a.dim == b.dim
        && a.shadow == b.shadow
        && a.progress == b.progress
        && a.accent == b.accent
        && a.accent_color == b.accent_color
        && a.icon == b.icon
        && a.fill == b.fill
        && a.crop == b.crop
}

/// Whether nothing in a frame is drawn in a way the drawing cannot do:
/// whichever of its tiles is there twice (`which` says which each is)
/// looks the same both times, and the two are kept to rows that have none
/// in common, so that no pixel of it is drawn twice. That is how a tile
/// is drawn in two parts, one under the snow and one over it; anything
/// else would show the wrong look, or show through itself.
fn drawn_once(frame: &[(usize, TileParams)], height: u32) -> bool {
    // (The rows a tile is kept to: all of them outside a band of none.)
    let rows = |p: &TileParams| parted(p.clip, (0.0, 0.0), height as f32).0;
    frame.iter().enumerate().all(|(index, (which, p))| {
        frame[..index]
            .iter()
            .filter(|(other, _)| other == which)
            .all(|(_, q)| {
                let (a, b) = (rows(p), rows(q));
                // One kept to no rows is not drawn at all: it was taken
                // out of where it was, to be drawn once, elsewhere.
                let nowhere = a.0 == a.1 || b.0 == b.1;
                nowhere || (same_look(p, q) && (a.1 <= b.0 || b.1 <= a.0))
            })
    })
}

/// The runs of words in a line of a label: for each, the cell it begins
/// in and the one after its last. Words a cell or two apart are one run
/// (so is what has a dot between, or a mark with a cell of its own colour
/// either side); more cells than `APART` with nothing in them part two
/// runs. `cells` are the cells there is something in, and how many wide
/// each is, in any order.
fn runs(cells: impl Iterator<Item = (usize, usize)>) -> Vec<(usize, usize)> {
    let mut cells: Vec<(usize, usize)> = cells.map(|(at, wide)| (at, at + wide.max(1))).collect();
    cells.sort_unstable();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (from, to) in cells {
        match runs.last_mut() {
            Some(run) if from <= run.1 + APART => run.1 = run.1.max(to),
            _ => runs.push((from, to)),
        }
    }
    runs
}

/// How much of a plate there is under a run of words: none while the
/// snow behind them, `risen` pixels high at its highest, is below the
/// line they are in, which begins `clear` pixels up; all of it once the
/// snow is `span` pixels into the line; and in between as much as the
/// snow has come. That is how much of it there is in the frame, at once:
/// words are never drawn with snow behind them and less of a plate than
/// this (see `laid`).
fn plated(risen: f32, clear: f32, span: f32) -> f32 {
    if clear < 0.0 {
        // (Words that are not over the snow at all: a title on its way.)
        return 0.0;
    }
    ((risen - clear) / span.max(1.0)).clamp(0.0, 1.0)
}

/// How much of the snow behind its words is not yet under the plate of
/// a title that is itself only so much there, being on its way up with
/// its window: as much as is wanting of the title. Plate and words come
/// together, the snow going down behind the words as they come, and all
/// of it is under the plate when they are all there. (The plate itself
/// is never faint for the words' sake: over snow that would be a grey
/// slab with nothing on it.)
fn short_of_its_words(opacity: f32) -> f32 {
    1.0 - opacity.clamp(0.0, 1.0)
}

/// A plate under a run of words: the part of the window it covers, how
/// dark it is (see `shadowed`), how much of it there is, from none to
/// all, as the snow asks, and how far up from its foot the snow behind
/// it comes, in pixels. `gone` is how much of that snow is not under it,
/// from none to all of it: none under words that are all there; less
/// with every frame under words that are coming up with their window;
/// and more with every frame once its words have gone.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plate {
    from: (f32, f32),
    to: (f32, f32),
    shade: f32,
    strength: f32,
    deep: f32,
    gone: f32,
}

impl Plate {
    /// Whether two plates are one: in the same part of the window, to
    /// the pixel. (Asked only of plates of one layout: see `Ground`.)
    fn is(&self, other: &Plate) -> bool {
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5;
        near(self.from, other.from) && near(self.to, other.to)
    }

    /// Whether nothing of another would show beside this one: it is in
    /// the same line, reaches as far either way, there is as much of it,
    /// and as much of the snow is under it.
    fn covers(&self, other: &Plate) -> bool {
        (self.from.1 - other.from.1).abs() < 0.5
            && (self.to.1 - other.to.1).abs() < 0.5
            && self.from.0 < other.from.0 + 0.5
            && self.to.0 > other.to.0 - 0.5
            && self.strength > other.strength - 0.01
            && self.gone < other.gone + 0.01
    }
}

/// How a place is laid out, as far as the plates over its window go: the
/// size of the app's window and its scale, how many places there are, and
/// where the drift on this one's window lies, which is where the window
/// is. Plates are remembered only for the layout they were put in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ground {
    viewport: (u32, u32),
    scale: f32,
    places: usize,
    lie: drift::Lie,
}

/// What is other than it was when a place's plates were last put: nothing
/// that matters to them, the words they are under, or the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Since {
    Same,
    Words,
    Ground,
}

/// What is other than it was: the place was laid out as `was` when its
/// plates were last put, if any were, and is laid out as `is` now; and
/// whether the title there is `said` by the same session in the same
/// words. A layout that is other in any way counts for more than words.
fn since(was: Option<Ground>, is: Ground, said: bool) -> Since {
    if was != Some(is) {
        Since::Ground
    } else if said {
        Since::Same
    } else {
        Since::Words
    }
}

/// The plates of a place: the layout they were put in, whose words they
/// were put under and which words, those that have words on them, and
/// those whose words have gone and that are on their way out. And how
/// many runs of words the title there has, as last counted, with what
/// was counted.
#[derive(Default)]
struct Plates {
    ground: Option<Ground>,
    words: Option<(SessionId, LabelKey)>,
    under: Vec<Plate>,
    going: Vec<Plate>,
    counted: Option<(SessionId, LabelKey, usize, usize)>,
}

impl Plates {
    /// Have none, and remember nothing.
    fn forget(&mut self) {
        self.ground = None;
        self.words = None;
        self.under.clear();
        self.going.clear();
    }
}

/// Put the plates of a place as they are `wanted` in this frame, `passed`
/// milliseconds after the last. Readable comes first: every plate that is
/// wanted has words on it, and is there in this same frame with all of it
/// that is wanted, whatever was there before and whatever has changed.
/// Nothing with words on it ever comes little by little.
///
/// What is left over is a plate whose words have gone, or are shorter
/// than they were, in a layout that is as it was: where no wanted plate
/// covers it, the snow it hid would be there all at once. So it goes
/// over a few frames (`PLATE_GOES`), and as it goes it does not fade,
/// which would show as a grey slab with nothing on it: it is drawn less
/// far down with each frame, and the snow comes up from under it (see
/// `plate_under`). When the layout is other than it was, nothing that was
/// there is kept at all: the snow itself is drawn anew then.
///
/// Returns whether any plate is still going: only then is there anything
/// to draw another frame for.
fn laid(
    under: &mut Vec<Plate>,
    going: &mut Vec<Plate>,
    wanted: Vec<Plate>,
    since: Since,
    passed: f32,
) -> bool {
    if since == Since::Ground {
        under.clear();
        going.clear();
    }
    let step = passed.clamp(0.0, PLATE_STEP) / PLATE_GOES;
    for plate in going.iter_mut() {
        plate.gone += step;
    }
    going.retain(|plate| plate.gone < 1.0);
    for old in under.drain(..) {
        // (Under the same words a plate is the one it was, with as much
        // of it as the snow asks for now. Under other words it is left
        // over, unless one of theirs hides all of it.)
        let stays = wanted
            .iter()
            .any(|plate| plate.covers(&old) || (since == Since::Same && plate.is(&old)));
        if !stays && old.strength > 0.0 && old.deep > 0.0 && old.gone < 1.0 {
            going.push(old);
        }
    }
    under.extend(wanted.into_iter().filter(|plate| plate.strength > 0.0));
    !going.is_empty()
}

/// Whether a title is drawn after the drift on its window, and so over
/// it: wherever the snow has `reached` it, whether or not it has any
/// plate, and wherever there is a plate in its place, which is drawn
/// after all that is not brought forward and would be over the words.
fn comes_forward(reached: bool, plates: usize) -> bool {
    reached || plates > 0
}

/// The plates of the two places, each with its place, in the order they
/// are given tiles to be drawn with: turn and turn about between the
/// places. (There is a tile for every one: see `tend_plates`. Were there
/// ever not, neither place would go without for the other's sake; and
/// those with words on them are given theirs before any that has none.)
fn in_turn(first: &[Plate], second: &[Plate]) -> Vec<(usize, Plate)> {
    let mut first = first.iter().map(|plate| (0, *plate));
    let mut second = second.iter().map(|plate| (1, *plate));
    let mut all = Vec::new();
    loop {
        let (a, b) = (first.next(), second.next());
        if a.is_none() && b.is_none() {
            return all;
        }
        all.extend(a.into_iter().chain(b));
    }
}

/// The runs of words in a session's title, by the cells of its line (see
/// `runs`); none in any other label.
fn title_runs(label: &Label) -> Vec<(usize, usize)> {
    let LabelKey::Session(text) = &label.text else {
        return Vec::new();
    };
    let cols = usize::from(label.surface.grid().cols).max(1);
    let row = label_rows(text, cols, false).swap_remove(0);
    let wide = |flags: u8| 1 + usize::from(flags & cell_flags::WIDE != 0);
    runs(row.iter().map(|at| (usize::from(at.x), wide(at.flags))))
}

/// How dark a window's shadow is so far above its top edge, the window's
/// halo being `glow` pixels wide: how much of what is under it there it
/// takes away. A window's title is drawn under its window, and so in its
/// shadow; brought forward to be drawn over the snow, it is made this
/// much darker itself, and so is its plate, and neither looks any other
/// than it did. (The sums are the shadow's own: see `scene.wgsl`.)
fn shadowed(above: f32, glow: f32) -> f32 {
    let glow = glow.max(1.0);
    0.55 * (-(above.max(0.0) + glow * 0.18) / (glow * 0.35)).exp()
}

/// How far up something is drawn for the snow on the edge it is on or is
/// coming down to: its foot is `above` the edge, and the snow under it
/// `high`. On the edge it stands on the snow; well over it, where it is;
/// and in between it comes down onto the snow evenly, never going up as
/// its foot goes down.
fn lifted(above: f32, high: f32) -> f32 {
    if high <= 0.0 || above < -1.0 {
        return 0.0;
    }
    (high - above.max(0.0) / 3.0).max(0.0)
}

/// How far up one who looks over an edge from behind it is drawn for the
/// snow on that edge: he is `over` the edge by so much, and the snow in
/// front of him `high`. Looking out as far as he does, he looks over the
/// snow as far as he would over the bare edge. He does not jump as he
/// comes up: behind the edge he is where he is, and he comes up through
/// the snow three times as fast as he comes up at all.
fn peeking(over: f32, high: f32) -> f32 {
    if high <= 0.0 || over <= 0.0 {
        return 0.0;
    }
    high.min(over * 2.0)
}

/// The plate drawn behind the button under the stack where the bank has
/// come up behind it: the colour of the window with nothing in it, the
/// button's shape and a pixel more all round, as strong as the button is,
/// and kept to the rows the bank can be in. The button's own fill is next
/// to see-through and its sign is white: over snow it could not be read.
/// Over its plate it is what it is on the bare window.
fn plate_behind(button: &TileParams, rows: (f32, f32)) -> TileParams {
    let [r, g, b] = BACKGROUND.map(|part| f32::from(part) / 255.0);
    TileParams {
        radius: button.radius + PLATE_EDGE,
        icon: Icon::Blank,
        fill: [r, g, b, 1.0],
        opacity: button.opacity,
        clip: Some(rows),
        ..TileParams::plain(button.center, button.size + Vec2::splat(2.0 * PLATE_EDGE))
    }
}

/// The plate under a run of words that the snow has come up behind: the
/// colour the window has there under the shadow of the session's window,
/// as dark as the plate says, with corners as round as a tag's, and as
/// much of it as there is. One that not all the snow is under (its
/// words have gone, or are still coming) is drawn down to where the snow
/// shows from under it and no further: what there is of it above the
/// snow is over nothing but the bare window, of which it is the colour,
/// and nothing of it is seen but that the snow is not as high there.
fn plate_under(plate: &Plate, scale: f32) -> TileParams {
    let [r, g, b] = BACKGROUND.map(|part| f32::from(part) / 255.0 * (1.0 - plate.shade));
    let (from, to) = (Vec2::from(plate.from), Vec2::from(plate.to));
    let foot = to.y - plate.gone.clamp(0.0, 1.0) * plate.deep;
    TileParams {
        radius: 4.0 * scale,
        icon: Icon::Blank,
        fill: [r, g, b, plate.strength.clamp(0.0, 1.0)],
        clip: (plate.gone > 0.0).then_some((from.y - 1.0, foot)),
        ..TileParams::plain(((from + to) / 2.0).extend(0.0), to - from)
    }
}

/// Whether the plow where it is would be drawn over any of what stands
/// in the window.
fn in_the_way(look: &plow::Look, there: &[snow::Patch]) -> bool {
    let ((left, top), (wide, high)) = look.place();
    there.iter().any(|patch| {
        patch.from.0 < left + wide
            && patch.to.0 > left
            && patch.from.1 < top + high
            && patch.to.1 > top
    })
}

/// The band the plow has to drive in, in a window laid out so: from the
/// lowest of what stays where it is down to the window's bottom edge.
/// That is the sessions' windows, and the button under the stack, whose
/// lower edge is at `button`, when the stack is so full that it is lower
/// than they are. (The tag under a window does not count: the plow goes
/// by in front of it.)
fn band_under(layout: &Layout, viewport: (u32, u32), scale: f32, button: f32) -> plow::Band {
    let windows = layout.centers.map(|(_, y)| y + layout.tile.1 / 2.0);
    let lowest = windows.into_iter().fold(button, f32::max);
    plow::Band {
        viewport,
        room: viewport.1 as f32 - lowest,
        scale,
    }
}

/// What some of a frame's tiles are to be kept to, for what is drawn of
/// them again over the settled snow (see `Workspace::settled_over`): which
/// of the tiles, and the rows of the window each is kept to where it is.
/// Two runs of rows: what is over the part drawn again and what is under
/// it, either of which may have nothing in it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Cuts(Vec<(usize, [Rows; 2])>);

impl Cuts {
    /// Keep a tile to some rows. (Each tile is told once.)
    fn keep(&mut self, index: usize, rows: [Rows; 2]) {
        if !self.has(index) {
            self.0.push((index, rows));
        }
    }

    /// Whether a tile is kept to anything.
    fn has(&self, index: usize) -> bool {
        self.0.iter().any(|(at, _)| *at == index)
    }

    /// The frame's tiles, each kept to what it is to be kept to: where it
    /// was among them, once for each run of rows that has any (and one
    /// kept to none at all once, to no rows: it is then not drawn).
    pub(super) fn of<T: Copy>(&self, tiles: Vec<(T, TileParams)>) -> Vec<(T, TileParams)> {
        if self.0.is_empty() {
            return tiles;
        }
        let mut kept = Vec::with_capacity(tiles.len() + self.0.len());
        for (index, (tile, p)) in tiles.into_iter().enumerate() {
            let Some((_, [first, second])) = self.0.iter().find(|(at, _)| *at == index) else {
                kept.push((tile, p));
                continue;
            };
            let to = |rows: &(f32, f32)| TileParams {
                clip: Some(*rows),
                ..p
            };
            kept.push((tile, to(first)));
            if second.1 > second.0 {
                kept.push((tile, to(second)));
            }
        }
        kept
    }
}

/// The snow in front of the feet of one who wades in the bank along the
/// bottom: the column of the bank it begins at, how high each of its
/// columns is, how high he stands, and how high the bank is under him
/// (and a column either side): all that its picture is made from.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Lip {
    pub(super) first: isize,
    heights: Vec<u8>,
    stands: usize,
    bank: Vec<u8>,
}

/// What a `plow:` step of a test asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PlowOrder {
    /// Set out now.
    Go,
    /// Be kept so far along, for a picture.
    At(f32),
    Off,
    /// Put the snow so many seconds of fall short of the plow's next
    /// moment.
    Due(f64),
}

/// How far along a picture of something crossing the window is to be
/// kept, as a test says it: a number, 0 being the start of the way and 1
/// its end. (Not just any number a float can be: there is no place that
/// is not a number.)
pub(super) fn held_at(text: &str) -> Result<f32> {
    let along: f32 = text.parse()?;
    if !along.is_finite() {
        anyhow::bail!("{text}: how far along must be a number, from 0 to 1");
    }
    Ok(along)
}

/// Read a `plow:` step. Anything after what it takes is a mistake, and
/// said to be.
fn plow_order(command: &str) -> Result<PlowOrder> {
    let usage = || anyhow::anyhow!("plow:go|at:FRACTION|off|due[:SECONDS]");
    let mut parts = command.split(':');
    let order = match parts.next() {
        Some("go") => PlowOrder::Go,
        Some("at") => PlowOrder::At(held_at(parts.next().ok_or_else(usage)?)?),
        Some("off") => PlowOrder::Off,
        Some("due") => {
            let short: f64 = parts.next().map(str::parse).transpose()?.unwrap_or(2.0);
            if !(short.is_finite() && short >= 0.0) {
                anyhow::bail!(
                    "plow:{command}: SECONDS is how long before the plow sets out, and cannot be less than none: after its moment no plow comes"
                );
            }
            PlowOrder::Due(short)
        }
        _ => return Err(usage()),
    };
    match parts.next() {
        Some(_) => Err(usage()),
        None => Ok(order),
    }
}

impl Workspace {
    /// Where the drift along the bottom lies: in the band under the
    /// sessions' windows, as high as the band is (it is there whether or
    /// not a session is open): up to the windows' lower edge, and never
    /// on a window.
    fn bottom_lie(&self) -> Option<drift::Lie> {
        let l = &self.layout;
        let room = self.viewport.1 as f32 - (l.centers[0].1 + l.tile.1 / 2.0);
        drift::Lie::along_the_bottom(self.viewport, room, self.scale)
    }

    /// How many places there are for a window to be up in: none with no
    /// session open, one, or two side by side.
    fn places(&self) -> usize {
        match (self.active, self.split) {
            (None, _) => 0,
            (Some(_), false) => 1,
            (Some(_), true) => 2,
        }
    }

    /// Where the drift on the window in a place lies: along the top edge
    /// a window at rest there has, and up to two thirds of the way up the
    /// row over it, in which the window's title is. It is the place's,
    /// not the session's: whichever window comes to rest there has it as
    /// the one before left it.
    fn place_lie(&self, place: usize) -> Option<drift::Lie> {
        let (l, s) = (&self.layout, self.scale);
        let (x, y) = l.centers[place.min(1)];
        let (left, top) = (x - l.tile.0 / 2.0, y - l.tile.1 / 2.0);
        // (Nothing is at the two thirds for it to keep a pixel short of:
        // it may come all the way up to them.)
        let room = (l.label_h + 2.0 * l.label_gap) * RISES + 1.0;
        let radius = pane_radius(s, 1.0);
        drift::Lie::on_a_window((left, top), left + l.tile.0, radius, room, s, place as u64)
    }

    /// Where the title of a window at rest in a place is, being so large:
    /// its plates are there while it is still on its way. (As
    /// `pane_label_params` puts it, over a window that is in its place.)
    fn title_rests(&self, place: usize, size: Vec2) -> snow::Patch {
        let (l, s) = (&self.layout, self.scale);
        let (x, y) = l.centers[place.min(1)];
        let center = Vec2::new(
            x - l.tile.0 / 2.0 + size.x / 2.0 + 6.0 * s,
            y - l.tile.1 / 2.0 - l.label_gap - size.y / 2.0,
        )
        .round();
        snow::Patch {
            from: (center - size / 2.0).into(),
            to: (center + size / 2.0).into(),
        }
    }

    /// Have a tile for every plate this frame can come to draw under the
    /// words over the windows: one for each run of words in the title
    /// that is up in each place, as the titles are now (this is done when
    /// they have been made for the frame, and before its tiles are), and
    /// one for each plate that is remembered, which may be on its way
    /// out. So a plate is drawn in the very frame it is first wanted in,
    /// however many there come to be: there is no most. The runs are
    /// counted again only when a title says something else, and nothing
    /// is done at all while it does not snow.
    pub(super) fn tend_plates(&mut self) {
        if !self.settling.falling {
            return;
        }
        let mut kept = self.settling.titled.borrow_mut();
        let mut plates = 0;
        for place in 0..self.places().min(kept.len()) {
            let up =
                (self.slots.iter()).find(|slot| self.column_of(slot.session.id) == Some(place));
            let Some((id, label)) =
                up.and_then(|slot| Some((slot.session.id, slot.pane_label.as_ref()?)))
            else {
                continue;
            };
            let cols = usize::from(label.surface.grid().cols);
            let counted = &mut kept[place].counted;
            let said = (counted.as_ref()).is_some_and(|(whose, said, in_cols, _)| {
                *whose == id && *said == label.text && *in_cols == cols
            });
            if !said {
                *counted = Some((id, label.text.clone(), cols, title_runs(label).len()));
            }
            plates += counted.as_ref().map_or(0, |counted| counted.3);
        }
        plates += kept
            .iter()
            .map(|kept| kept.under.len() + kept.going.len())
            .sum::<usize>();
        drop(kept);
        while self.settling.plates.len() < plates {
            let plate = self.scene.create_button(&self.gpu);
            self.settling.plates.push(plate);
        }
    }

    /// Whether a tile is a session's window at rest in a place: there,
    /// whole and full size, whichever session's it is (the one that is up
    /// there, or the one before it, which holds the place until the next
    /// has come to cover it).
    fn rests_in(&self, place: usize, tile: &TileGpu, p: &TileParams) -> bool {
        let l = &self.layout;
        let (x, y) = l.centers[place.min(1)];
        let there = p.center.z == 0.0
            && (p.center.x - x).abs() < 0.5
            && (p.center.y - y).abs() < 0.5
            && (p.size.x - l.tile.0).abs() < 0.5
            && (p.size.y - l.tile.1).abs() < 0.5;
        there
            && p.opacity >= 0.999
            && self
                .slots
                .iter()
                .any(|slot| std::ptr::eq(tile, &slot.pane_tile))
    }

    /// How many pixels high a drift on a window may be: what there is
    /// room for in the row over the window.
    fn window_room(&self) -> usize {
        self.place_lie(0).map_or(0, |lie| lie.deepest)
    }

    /// The band the plow has to drive in, as the window is laid out now.
    fn plow_band(&self) -> plow::Band {
        let button = self.new_button_params();
        let button = button.center.y + button.size.y / 2.0;
        band_under(&self.layout, self.viewport, self.scale, button)
    }

    /// Why the plow cannot drive now, if it cannot. (For a test's step
    /// and for diagnostics: a frame goes by what the snow was just told.)
    fn plow_stopped(&self) -> Option<&'static str> {
        plow_stopped(
            snow::in_season(),
            self.options.config.snow,
            self.window_visible,
        )
    }

    /// Let the plow's time pass, see how much snow lies now, and have the
    /// pictures there are to draw of both; returns when the plow next
    /// moves, while it is crossing, which is the only thing here that asks
    /// for a frame. While it does not snow there is nothing of any of it.
    /// (Whether it does is what the flakes were told a moment ago: the
    /// season is not asked about again.)
    pub(super) fn tend_drift(&mut self, now: Instant) -> Option<Instant> {
        let band = drift::falling(self.snow.clock()).then(|| self.plow_band());
        let wall = band.and_then(|_| plow::wall());
        let turns = &mut self.turns.turns;
        let next = self
            .settling
            .tend_in_turn(now, wall, self.snow.clock(), band, turns);
        band?;

        // The plow's picture, while it crosses.
        match self.settling.plow_look {
            None => self.settling.plow_view = None,
            Some(look) => {
                let view = self.settling.plow_view.get_or_insert_with(|| {
                    let (width, height) = (plow::WIDTH as u32, plow::HEIGHT as u32);
                    let (sprite, pixels) = self.scene.create_pixels(&self.gpu, width, height);
                    PlowView {
                        sprite,
                        pixels,
                        drawn: None,
                    }
                });
                if view.drawn != Some(look.frame) {
                    let rgba = plow::picture(look.frame);
                    Scene::write_pixels(&self.gpu, &view.pixels, &rgba);
                    view.drawn = Some(look.frame);
                    let written = &self.settling.written;
                    written.set(written.get().and(rgba.len()));
                }
            }
        }

        // A picture for the bottom, and for each place a window can be up
        // in, of the size it needs now; and the plate behind the button
        // under the stack. (Those under the words over a window are
        // seen to when the words are: see `tend_plates`.)
        if self.settling.plate.is_none() {
            self.settling.plate = Some(self.scene.create_button(&self.gpu));
        }
        let bottom = self.bottom_lie();
        let fit = (self.settling.bottom.as_ref().zip(bottom.as_ref()))
            .is_some_and(|(stretch, lie)| stretch.fits(lie));
        if !fit {
            self.settling.bottom = bottom.map(|lie| Stretch::new(&self.scene, &self.gpu, &lie));
        }
        let lies: Vec<drift::Lie> = (0..self.places())
            .filter_map(|place| self.place_lie(place))
            .collect();
        let fit = self.settling.windows.len() == lies.len()
            && self
                .settling
                .windows
                .iter()
                .zip(&lies)
                .all(|(stretch, lie)| stretch.fits(lie));
        if !fit {
            self.settling.windows = lies
                .iter()
                .map(|lie| Stretch::new(&self.scene, &self.gpu, lie))
                .collect();
        }
        next
    }

    /// What has settled, to draw over the tiles there are in the window:
    /// the drift along the bottom, the drift on each window at rest, and
    /// the plow. `tiles` are the frame's, from the back to the front, and
    /// `held` is where among them the preview being dragged begins (the
    /// button under the stack comes next, then the windows).
    ///
    /// A drift is drawn over all that stands in the window, so that no
    /// window's shadow lies on the snow, and keeps clear of it by itself:
    /// a column stops short of whatever is over it. But some things it
    /// does not keep clear of, and those are drawn over it in their turn:
    ///
    /// What is on its way (a window going into the stack or coming out, a
    /// preview being dragged) has no say in how the snow lies: the snow
    /// does not move because a window flies past. Along the bottom such a
    /// thing goes by in front of the bank, as it goes by in front of the
    /// button there.
    ///
    /// What the bank along the bottom passes behind (the button under the
    /// stack and the tag under the focused window) is in front of it too,
    /// the button on a plate.
    ///
    /// So along the bottom, in the rows the bank can be in, whatever the
    /// bank has come up behind of all that the frame draws from the
    /// dragged preview on is drawn after the bank, in the order it had,
    /// and with it whatever lies over that: what of each tile is in those
    /// rows, but not the shadow under it, which stays under the snow (so
    /// a window at rest, whose lower edge is over those rows, is left as
    /// it is). Where no snow is behind anything, nothing is drawn in any
    /// other order than it ever was. Such
    /// a tile is in the frame more than once, looking the same each time
    /// and kept to other rows each time: no pixel of it is drawn twice
    /// (see `drawn_over` and `drawn_once`). The first is still among
    /// `tiles`: what it is to be kept to there is the second thing
    /// returned, for the frame to do when it has no more to ask of the
    /// tiles as they are.
    ///
    /// On a window a storm's drift comes up behind the window's title and
    /// the tags beside it. A tag has a face; the title has none, and gets
    /// a plate under each run of its words that the snow is behind, as
    /// much of one as the snow asks for, in the frame the words are drawn
    /// in; a plate left over from words that have gone goes over a few
    /// frames (`sooner` is told when the next of those is due, and of
    /// nothing once no plate is going).
    /// Whichever of them the snow has reached is taken out of where it
    /// was and drawn after the drift and the plates, once: a title always,
    /// whatever plates there are.
    ///
    /// These are only pictures. Nothing that finds what is under the
    /// pointer knows of them, and they are no part of what the flakes
    /// keep clear of or are hidden by.
    pub(super) fn settled_over<'a>(
        &'a self,
        now: Instant,
        tiles: &[Tile<'a>],
        held: usize,
        sooner: &mut impl FnMut(Instant),
    ) -> (Vec<Tile<'a>>, Cuts) {
        let settling = &self.settling;
        let mut cuts = Cuts::default();
        if !settling.falling {
            settling.shown.set([false; 2]);
            return (Vec::new(), cuts);
        }
        // (How long since the plates were last put: a frame.)
        let passed = (settling.eased.replace(Some(now))).map_or(PLATE_STEP, |last| {
            now.saturating_duration_since(last).as_secs_f32() * 1000.0
        });
        let (viewport, s) = (self.viewport, self.scale);
        let height = viewport.1 as f32;
        let stood: Vec<Option<snow::Patch>> =
            tiles.iter().map(|(_, p)| stands(viewport, p)).collect();
        let which = |tile: &TileGpu| tiles.iter().position(|(at, _)| std::ptr::eq(*at, tile));
        // What is what among the tiles: the button under the stack, the
        // tags (and which of them), the windows and their titles.
        let button = which(&self.new_button);
        let tag_of = |tile: &TileGpu| {
            (self.tags.iter()).position(|tag| {
                tag.as_ref()
                    .is_some_and(|tag| std::ptr::eq(tile, &tag.tile))
            })
        };
        let tags: Vec<Option<usize>> = tiles.iter().map(|(tile, _)| tag_of(tile)).collect();
        let first_tag = tags.iter().position(Option::is_some).unwrap_or(tiles.len());
        let pane =
            |tile: &TileGpu| (self.slots.iter()).any(|slot| std::ptr::eq(tile, &slot.pane_tile));
        let title_of = |tile: &TileGpu| {
            self.slots.iter().find_map(|slot| {
                let label = slot.pane_label.as_ref()?;
                std::ptr::eq(tile, &label.tile).then_some(label)
            })
        };
        let at_rest =
            |(tile, p): &Tile| (0..self.places()).any(|place| self.rests_in(place, tile, p));
        // What is on its way: the dragged preview and all that goes with
        // it, and every window that is not at rest with all that goes
        // with that (its title comes before it, the rest after).
        let windows = button.map_or(first_tag, |button| button + 1)..first_tag;
        let mut moving = vec![false; tiles.len()];
        let mut resting = None;
        for index in 0..tiles.len() {
            if button.is_some_and(|button| (held..button).contains(&index)) {
                moving[index] = true;
            } else if windows.contains(&index) {
                let (tile, _) = tiles[index];
                if title_of(tile).is_some() {
                    let next = tiles[index + 1..windows.end.max(index + 1)]
                        .iter()
                        .find(|(tile, _)| pane(tile));
                    resting = next.map(at_rest);
                } else if pane(tile) {
                    resting = Some(at_rest(&tiles[index]));
                }
                moving[index] = resting == Some(false);
            }
        }
        let mut over: Vec<Tile<'a>> = Vec::new();

        // The bank along the bottom.
        if let Some((lie, stretch)) = self.bottom_lie().zip(settling.bottom.as_ref())
            && stretch.fits(&lie)
        {
            let band = (lie.place().0.1, height);
            let roles: Vec<Role> = (0..tiles.len())
                .map(|index| {
                    let p = &tiles[index].1;
                    let low = stood[index].is_some_and(|patch| patch.from.1 >= band.0 - 1.0);
                    // (A window has no say, at rest or not: how high the
                    // bank may be under the windows is the layout's to
                    // say, and one a hair out of its place as it lands
                    // is not to take a row off the bank.)
                    if moving[index] || windows.contains(&index) {
                        Role::Passes
                    } else if Some(index) == button || (tags[index].is_some() && low) {
                        Role::Hides { brow: p.radius }
                    } else {
                        Role::Stands
                    }
                })
                .collect();
            let cleared = lie.behind(settling.reach(viewport.0));
            let (behind, ahead) = (settling.lies.behind, settling.lies.ahead);
            // (And where snowballs have rolled.)
            let tracks = (self.runner_tracks().into_iter())
                .map(|(from, to, lies)| (lie.behind(from)..lie.behind(to), lies))
                .filter(|(columns, _)| !columns.is_empty())
                .collect();
            let asked = Asked {
                lie,
                // (Where there is only the one part, it is all there is
                // to ask about.)
                lying: match cleared {
                    0 => (ahead, ahead),
                    all if all == lie.columns => (behind, behind),
                    _ => (behind, ahead),
                },
                cleared,
                near: lie.near(&kept_clear(&stood, &roles)),
                tracks,
            };
            if let Some(bank) = stretch.tile(&self.gpu, asked, &settling.written) {
                over.push(bank);
                let drawn = stretch.drawn.borrow();
                // The plate behind the button, where the bank has come up
                // behind it.
                if let Some(((button, patch), plate)) = button
                    .and_then(|button| Some((button, stood[button]?)))
                    .zip(settling.plate.as_ref())
                    && lie.reaches(&drawn.heights, &patch)
                {
                    over.push((plate, plate_behind(&tiles[button].1, band)));
                }
                // And in the rows the bank can be in, whatever the bank
                // has come up behind, of all that is drawn from the
                // dragged preview on, comes after it: what of each is
                // there, but not its shadow or its glow. So does whatever
                // lies over one of those, to be over it still.
                let mut ahead: Vec<snow::Patch> = Vec::new();
                for index in held.min(tiles.len())..tiles.len() {
                    let (tile, p) = tiles[index];
                    let Some(patch) = stood[index] else {
                        continue;
                    };
                    let body = (p.glow_radius > 0.0).then_some(patch.to.1);
                    let met = |other: &snow::Patch| {
                        other.from.0 < patch.to.0
                            && other.to.0 > patch.from.0
                            && other.from.1 < patch.to.1
                            && other.to.1 > patch.from.1
                    };
                    if !(lie.reaches(&drawn.heights, &patch) || ahead.iter().any(met)) {
                        continue;
                    }
                    ahead.push(snow::Patch {
                        from: (patch.from.0, patch.from.1.max(band.0)),
                        to: patch.to,
                    });
                    let Some((kept, again)) = drawn_over(p.clip, body, band, height) else {
                        continue;
                    };
                    cuts.keep(index, kept);
                    over.push((
                        tile,
                        TileParams {
                            clip: Some(again),
                            ..p
                        },
                    ));
                }
            }
        }

        // The drift on each window at rest.
        let mut shown = [false; 2];
        let lies = (0..self.places()).filter_map(|place| Some((place, self.place_lie(place)?)));
        let mut drifts = Vec::new();
        for ((place, lie), stretch) in lies.zip(&settling.windows) {
            if !stretch.fits(&lie) || !tiles.iter().any(|(tile, p)| self.rests_in(place, tile, p)) {
                continue;
            }
            let roles: Vec<Role> = (0..tiles.len())
                .map(|index| {
                    let (tile, p) = tiles[index];
                    // (Of the windows only the title of one at rest has
                    // a say: the drift does not top it. The windows
                    // themselves it lies on, and a title on its way up
                    // with its window is not over it yet.)
                    if windows.contains(&index) {
                        if title_of(tile).is_some() && !moving[index] {
                            Role::Hides { brow: 0.0 }
                        } else {
                            Role::Passes
                        }
                    } else if moving[index] {
                        Role::Passes
                    } else if tags[index].is_some_and(|tag| tag != VERSION_TAG) {
                        Role::Hides { brow: p.radius }
                    } else {
                        Role::Stands
                    }
                })
                .collect();
            let lying = settling.lies.all;
            let asked = Asked {
                lie,
                lying: (lying, lying),
                cleared: 0,
                near: lie.near(&kept_clear(&stood, &roles)),
                tracks: Vec::new(),
            };
            if let Some(drift) = stretch.tile(&self.gpu, asked, &settling.written) {
                over.push(drift);
                shown[place.min(1)] = true;
                drifts.push((place.min(1), lie, stretch));
            }
        }
        settling.shown.set(shown);
        // What the snow has come up behind there. First the titles: each
        // run of the words of the title that is up in a place has a
        // plate where the title rests, as much of one as the snow has
        // come up behind it, all of that in this frame; there already,
        // as much as the title is, while that is on its way up with its
        // window. What plates are left over from other words go over a
        // few frames, and none is kept from another layout (see `laid`).
        let mut forward: Vec<Tile<'a>> = Vec::new();
        let mut kept = settling.titled.borrow_mut();
        for place in 0..kept.len() {
            // (Where no drift is drawn there is nothing to cover.)
            if !shown[place] {
                kept[place].forget();
            }
        }
        let mut going = false;
        for (place, lie, stretch) in &drifts {
            let up =
                (self.slots.iter()).find(|slot| self.column_of(slot.session.id) == Some(*place));
            let title = up
                .and_then(|slot| slot.pane_label.as_ref())
                .and_then(|label| Some((which(&label.tile)?, label)));
            let drawn = stretch.drawn.borrow();
            let mut wanted = Vec::new();
            if let Some((index, label)) = title
                && matches!(label.text, LabelKey::Session(_))
            {
                let p = &tiles[index].1;
                let rest = self.title_rests(*place, p.size);
                debug_assert!(
                    moving[index]
                        || stood[index].is_none_or(|patch| {
                            (patch.from.0 - rest.from.0).abs() < 1.5
                                && (patch.to.1 - rest.to.1).abs() < 1.5
                        }),
                    "a title at rest is not where its plates are put"
                );
                let clear = lie.foot - rest.to.1;
                let line = rest.to.1 - rest.from.1;
                let span = PLATED * line;
                let risen = |from: f32, to: f32| plated(drawn.risen(lie, from, to), clear, span);
                // (Only where the snow is as high as the line the words
                // are in is any of this worked out.)
                if risen(rest.from.0, rest.to.0) > 0.0 {
                    let cols = usize::from(label.surface.grid().cols).max(1);
                    let across = p.size.x / cols as f32;
                    let shade = shadowed(self.layout.label_gap + p.size.y / 2.0, 30.0 * s);
                    // (As much as the snow asks for, over as much of
                    // the snow as goes with a title that is faint while
                    // it is on its way up with its window: plate and
                    // words come together, and no plate stands waiting
                    // for words.)
                    let short = short_of_its_words(p.opacity);
                    for (from, to) in title_runs(label) {
                        let from = (rest.from.0 + from as f32 * across - across / 2.0).round();
                        let to = (rest.from.0 + to as f32 * across + across / 2.0).round();
                        wanted.push(Plate {
                            from: (from, rest.from.1),
                            to: (to, rest.to.1),
                            shade,
                            strength: risen(from, to),
                            deep: (drawn.high(lie, from, to) - clear).clamp(0.0, line),
                            gone: short,
                        });
                    }
                }
            }
            // What they were put for the last time, and what is other
            // now: the layout, or whose words they are and which.
            let here = &mut kept[*place];
            let ground = Ground {
                viewport,
                scale: s,
                places: self.places(),
                lie: *lie,
            };
            let words = title
                .zip(up)
                .map(|((_, label), slot)| (slot.session.id, &label.text));
            let said = match (&here.words, words) {
                (Some((whose, said)), Some((id, text))) => *whose == id && said == text,
                (None, None) => true,
                _ => false,
            };
            let since = since(here.ground, ground, said);
            if since != Since::Same {
                here.ground = Some(ground);
                here.words = words.map(|(id, text)| (id, text.clone()));
            }
            laid(&mut here.under, &mut here.going, wanted, since, passed);
            // (What comes up from under a plate that is going is the
            // snow as it lies now, which is higher than it lay behind
            // the words: a drift keeps low behind a title. Where none
            // lies, there is nothing for the plate to go slowly for.)
            for plate in &mut here.going {
                let hid = drawn.high(lie, plate.from.0, plate.to.0) - (lie.foot - plate.to.1);
                plate.deep = hid.clamp(0.0, plate.to.1 - plate.from.1);
            }
            here.going.retain(|plate| plate.deep > 0.0);
            going |= !here.going.is_empty();
            // The title itself comes after the drift and the plates,
            // wherever there is snow behind it or a plate in its place,
            // and whatever there is in the other place: taken out of
            // where it was, under its window's shadow, and as dark as
            // that shadow made it.
            let plates = here.under.len() + here.going.len();
            if let Some((index, _)) = title
                && let Some(patch) = stood[index]
                && !cuts.has(index)
                && comes_forward(lie.reaches(&drawn.heights, &patch), plates)
            {
                let (tile, p) = tiles[index];
                let shade = shadowed(self.layout.label_gap + p.size.y / 2.0, 30.0 * s);
                cuts.keep(index, [(0.0, 0.0); 2]);
                let dim = 1.0 - (1.0 - p.dim) * (1.0 - shade);
                forward.push((tile, TileParams { dim, ..p }));
            }
        }
        // (Those with words on them are given their tiles first.)
        let mut put = in_turn(&kept[0].under, &kept[1].under);
        put.append(&mut in_turn(&kept[0].going, &kept[1].going));
        drop(kept);
        debug_assert!(
            put.len() <= settling.plates.len(),
            "a plate has no tile to be drawn with"
        );
        for ((_, plate), tile) in put.iter().zip(&settling.plates) {
            over.push((tile, plate_under(plate, s)));
        }
        // (A frame soon while any plate is going, and none for the
        // plates once every one is as it should be.)
        if going {
            sooner(now + PLATE_FRAME);
        }
        // Then the tags the snow has reached.
        for (index, (tile, p)) in tiles.iter().enumerate() {
            let Some(patch) = stood[index] else {
                continue;
            };
            let reached = |(_, lie, stretch): &(usize, drift::Lie, &Stretch)| {
                lie.reaches(&stretch.drawn.borrow().heights, &patch)
            };
            if tags[index].is_some_and(|tag| tag != VERSION_TAG)
                && !cuts.has(index)
                && drifts.iter().any(reached)
            {
                cuts.keep(index, [(0.0, 0.0); 2]);
                forward.push((*tile, *p));
            }
        }
        over.append(&mut forward);

        // The plow drives in front of the snow it is clearing, and of the
        // tag under a window; anything else in its way, and it is left
        // out of the frame.
        if let Some((view, look)) = settling.plow_view.as_ref().zip(settling.plow_look) {
            // (All of them: the one for the prompts and the one for
            // dictation beside it, and the one for the changes.)
            let low = [PROMPTS_TAG, DICTATE_TAG, CHANGES_TAG]
                .map(|tag| (self.tags[tag].as_ref()).and_then(|tag| which(&tag.tile)));
            let fixed: Vec<snow::Patch> = (stood.iter().enumerate())
                .filter(|(index, _)| !low.contains(&Some(*index)))
                .filter_map(|(_, patch)| *patch)
                .collect();
            if !in_the_way(&look, &fixed) {
                let ((left, top), (wide, high)) = look.place();
                let size = Vec2::new(wide, high);
                let center = Vec2::new(left, top) + size / 2.0;
                over.push((&view.sprite, TileParams::plain(center.extend(0.0), size)));
            }
        }
        debug_assert!(
            {
                let id = |tile: &TileGpu| std::ptr::from_ref(tile) as usize;
                let kept = cuts.of(tiles.to_vec());
                let frame: Vec<(usize, TileParams)> = (kept.iter().chain(&over))
                    .map(|(tile, p)| (id(tile), *p))
                    .collect();
                let twice = |tile: &TileGpu| tiles.iter().any(|(at, _)| std::ptr::eq(*at, tile));
                let mine: Vec<(usize, TileParams)> = frame
                    .iter()
                    .filter(|(which, _)| {
                        over.iter()
                            .any(|(tile, _)| id(tile) == *which && twice(tile))
                    })
                    .copied()
                    .collect();
                drawn_once(&mine, viewport.1)
            },
            "a tile the settled snow draws again is drawn twice over the same rows, or with another look"
        );
        (over, cuts)
    }

    /// How far up a thing is to be drawn for the snow on the window it is
    /// on or coming down to, given the part of the window its picture
    /// covers: so that a bird on a window's top edge sits on the drift
    /// there and not in it. By the drift as the last frame drew it.
    pub(super) fn lift_on_the_drift(&self, from: (f32, f32), to: (f32, f32)) -> f32 {
        self.up_for_the_drift(from, to, |lie, high| lifted(lie.foot - to.1, high))
    }

    /// How far up something is drawn for the snow on a window, by a rule
    /// that is given each window's drift and how high it is drawn under
    /// the middle of the thing.
    fn up_for_the_drift(
        &self,
        from: (f32, f32),
        to: (f32, f32),
        rule: impl Fn(&drift::Lie, f32) -> f32,
    ) -> f32 {
        let settling = &self.settling;
        if !settling.falling {
            return 0.0;
        }
        let shown = settling.shown.get();
        let lies = (0..self.places()).filter_map(|place| Some((place, self.place_lie(place)?)));
        lies.zip(&settling.windows)
            .filter(|((place, lie), stretch)| shown[(*place).min(1)] && stretch.fits(lie))
            .map(|((_, lie), stretch)| {
                // (Under the middle of it: its feet.)
                let (middle, reach) = ((from.0 + to.0) / 2.0, (to.0 - from.0) / 4.0);
                let drawn = stretch.drawn.borrow();
                let high = drawn.high(&lie, middle - reach, middle + reach);
                rule(&lie, high)
            })
            .fold(0.0, f32::max)
    }

    /// A present as it is drawn and found under the pointer: on the drift
    /// of the window it lies on, as a bird is. (One that floats lies on
    /// nothing.)
    pub(super) fn present_on_the_drift(
        &self,
        look: Option<santa::present::Look>,
    ) -> Option<santa::present::Look> {
        let look = look?;
        if look.floats() {
            return Some(look);
        }
        let bounds = look.bounds();
        // (And no higher than leaves all of it in sight.)
        let lift = self.lift_on_the_drift(bounds.from, bounds.to).round();
        let lift = lift.min(bounds.from.1.max(0.0).floor());
        Some(santa::present::Look {
            y: look.y - lift,
            ..look
        })
    }

    /// A visitor's tile as it is drawn: on the drift of the window it is
    /// on.
    pub(super) fn tile_on_the_drift<'a>(&self, (tile, p): Tile<'a>) -> Tile<'a> {
        let half = p.size / 2.0;
        let from = (p.center.x - half.x, p.center.y - half.y);
        let to = (p.center.x + half.x, p.center.y + half.y);
        let lift = self.lift_on_the_drift(from, to).round();
        let center = Vec3::new(p.center.x, p.center.y - lift, p.center.z);
        (tile, TileParams { center, ..p })
    }

    /// The tile of one who looks over a window's top edge from behind the
    /// window, as it is drawn: looking over the drift on that edge, which
    /// is in front of him as the window is. (One who looks round a
    /// window's side is not over its top edge, and stays where he is.)
    pub(super) fn tile_behind_the_drift<'a>(&self, (tile, p): Tile<'a>) -> Tile<'a> {
        let half = p.size / 2.0;
        let from = (p.center.x - half.x, p.center.y - half.y);
        let to = (p.center.x + half.x, p.center.y + half.y);
        let lift = self.up_for_the_drift(from, to, |lie, high| {
            let right = lie.left + (lie.columns as u32 * lie.pixel) as f32;
            let behind = from.0 >= lie.left && to.0 <= right && to.1 > lie.foot;
            if behind {
                peeking(lie.foot - from.1, high)
            } else {
                0.0
            }
        });
        let center = Vec3::new(p.center.x, p.center.y - lift.round(), p.center.z);
        (tile, TileParams { center, ..p })
    }

    /// How high the bank along the bottom stands between two places across
    /// the window, on average, in physical pixels, as the last frame drew
    /// it: what crosses the bottom walks on it.
    pub(super) fn bank_under(&self, from: f32, to: f32) -> f32 {
        let settling = &self.settling;
        let (Some(lie), Some(stretch)) = (self.bottom_lie(), settling.bottom.as_ref()) else {
            return 0.0;
        };
        if !settling.falling || !stretch.fits(&lie) {
            return 0.0;
        }
        let drawn = stretch.drawn.borrow();
        // (Past either end of the bank, what lies at that end.)
        let first = lie.behind(from).min(drawn.heights.len().saturating_sub(1));
        let last = lie.behind(to).max(first + 1).min(drawn.heights.len());
        let Some(columns) = drawn.heights.get(first..last).filter(|c| !c.is_empty()) else {
            return 0.0;
        };
        let sum: u32 = columns.iter().map(|high| u32::from(*high)).sum();
        sum as f32 / columns.len() as f32 * lie.pixel as f32
    }

    /// How deep the bank along the bottom is on the whole, in the snow's
    /// pixels: as the last frame drew it; or, where none has been drawn at
    /// this size yet (the first frame, or the first after a resize), as
    /// deep as it will be drawn, by how much lies on the side of the
    /// plow's line where less does.
    pub(super) fn bank_depth(&self) -> f32 {
        let Some(lie) = self.bottom_lie() else {
            return 0.0;
        };
        if self.bank_drawn(&lie) {
            return self.bank_under(0.0, self.viewport.0 as f32) / lie.pixel as f32;
        }
        let lies = self.bottom_lies();
        drift::bank(lies.behind.min(lies.ahead), lie.deepest) as f32
    }

    /// Whether the last frame drew the bank along the bottom as it is to
    /// be drawn at this size, while it snows.
    fn bank_drawn(&self, lie: &drift::Lie) -> bool {
        let settling = &self.settling;
        settling.falling
            && settling
                .bottom
                .as_ref()
                .is_some_and(|stretch| stretch.fits(lie) && stretch.drawn.borrow().asked.is_some())
    }

    /// How much lies along the bottom, behind the plow's line and ahead of
    /// it: as the last frame worked it out, or (where it has not drawn the
    /// bank at this size yet) as it is now.
    fn bottom_lies(&self) -> drift::Lies {
        let settling = &self.settling;
        if self.bottom_lie().is_some_and(|lie| self.bank_drawn(&lie)) {
            return settling.lies;
        }
        let clock = self.snow.clock();
        let cleared = settling.plow.cleared(clock);
        drift::Settled::default().lies(clock, cleared.since, cleared.before)
    }

    /// Where along the bottom the bank is drawn less deep than `enough`
    /// of the snow's pixels: behind the plow, or ahead of it, and in
    /// snowballs' tracks; from where to where across the window in
    /// physical pixels, those that touch or overlap as one, the first
    /// first (and any past the last place there is as part of the last).
    /// All of it, where there is no bank at all.
    pub(super) fn bank_bare(&self, enough: f32) -> [Option<(f32, f32)>; crate::runners::BARE] {
        let width = self.viewport.0 as f32;
        let mut bare = [None; crate::runners::BARE];
        let Some(lie) = self.bottom_lie() else {
            bare[0] = Some((0.0, width));
            return bare;
        };
        let lies = self.bottom_lies();
        let shallow = |lying: f64| (drift::bank(lying, lie.deepest) as f32) < enough;
        let mut spans: Vec<(f32, f32)> = self
            .runner_tracks()
            .into_iter()
            .filter(|(.., lying)| shallow(*lying))
            .map(|(from, to, _)| (from, to))
            .collect();
        let reach = self.settling.reach(self.viewport.0).min(width);
        if shallow(lies.behind) {
            spans.push((0.0, reach));
        }
        if shallow(lies.ahead) && reach < width {
            spans.push((reach, width));
        }
        spans.retain(|(from, to)| to > from);
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut count = 0;
        for (from, to) in spans {
            match bare[..count].last_mut() {
                Some(Some(last)) if from <= last.1 || count == crate::runners::BARE => {
                    last.1 = last.1.max(to);
                }
                _ => {
                    bare[count] = Some((from, to));
                    count += 1;
                }
            }
        }
        bare
    }

    /// The snow in front of the feet of one who crosses the bottom in a
    /// bank deeper than he may stand high (see `drift::lip`): he is `wide`
    /// of the snow's pixels wide with his left edge at `x`, stands
    /// `stands` of them over the bottom edge and wades `wades` deep at the
    /// most. By the bank as the last frame drew it. None where he stands
    /// on the snow, or there is none.
    pub(super) fn bank_lip(&self, x: f32, wide: usize, stands: usize, wades: usize) -> Option<Lip> {
        let settling = &self.settling;
        let (lie, stretch) = self.bottom_lie().zip(settling.bottom.as_ref())?;
        if !settling.falling || !stretch.fits(&lie) {
            return None;
        }
        let drawn = stretch.drawn.borrow();
        let first = ((x - lie.left) / lie.pixel as f32).round() as isize;
        // (Past either end of the bank there is none.)
        let high = |index: isize| {
            let column = usize::try_from(first + index).ok()?;
            drawn.heights.get(column).copied()
        };
        let bank: Vec<u8> = (0..wide as isize)
            .map(|index| high(index).unwrap_or(0))
            .collect();
        let heights = drift::lip(&bank, stands, wades);
        heights.iter().any(|high| *high > 0).then(|| Lip {
            first,
            heights,
            stands,
            // (And the column either side: a pixel's colour goes by its
            // neighbours.)
            bank: (-1..=wide as isize)
                .map(|index| high(index).unwrap_or(0))
                .collect(),
        })
    }

    /// That snow as a picture `rows` high (see `drift::lip_picture`).
    pub(super) fn lip_picture(&self, lip: &Lip, rows: usize) -> Option<Vec<u8>> {
        let (lie, stretch) = self.bottom_lie().zip(self.settling.bottom.as_ref())?;
        let drawn = stretch.drawn.borrow();
        let (bank, which) = (&drawn.heights, lie.which);
        Some(drift::lip_picture(
            bank,
            which,
            lip.first,
            &lip.heights,
            lip.stands,
            rows,
        ))
    }

    /// For tests: `after:SECONDS` puts the snow where the next storm
    /// ended that long ago (in seconds of fall): at `after:0` its wind has
    /// just dropped, the drift is what the storm left and the plow is
    /// still to come; some minutes after, the plow has been and the rest
    /// is melting.
    pub fn drift_command(&mut self, command: &str) -> Result<()> {
        let usage = || anyhow::anyhow!("drift:after:SECONDS");
        let ("after", after) = command.split_once(':').ok_or_else(usage)? else {
            return Err(usage());
        };
        let after: f64 = after.parse()?;
        if !after.is_finite() {
            return Err(usage());
        }
        let clock = self.snow.clock();
        let (ends, _) =
            plow::next(clock).ok_or_else(|| anyhow::anyhow!("this seed has no storm to come"))?;
        self.snow.put(snow::Clock::at(clock.seed(), ends + after));
        Ok(())
    }

    /// For tests: `go` sends the plow across now, whatever the weather,
    /// and `at:FRACTION` keeps it that far along (0 is just out of sight
    /// on the left, 1 on the right) for a picture, the bottom clear behind
    /// it; `off` puts it away, and the bottom is as the weather alone
    /// leaves it. `due` puts the snow two seconds short of the moment the
    /// plow next sets out by itself, which is after the storm now on or
    /// just over if that plow is still to come, and otherwise after the
    /// next one (`due:SECONDS`, that many short of it): it then comes as
    /// it does in the app. Where it cannot drive (it is not the season,
    /// the snow is off, the window cannot be seen, there is no room for
    /// it under the windows), `go` and `at` say so: a test that asks for
    /// a plow and gets none must not pass for it.
    pub fn plow_command(&mut self, command: &str) -> Result<()> {
        let held = match plow_order(command)? {
            PlowOrder::Go => None,
            PlowOrder::At(along) => Some(along),
            PlowOrder::Off => {
                self.settling.plow.away();
                return Ok(());
            }
            PlowOrder::Due(short) => {
                let clock = self.snow.clock();
                let (_, moment) = plow::next(clock)
                    .ok_or_else(|| anyhow::anyhow!("this seed has no storm to come"))?;
                self.snow.put(snow::Clock::at(clock.seed(), moment - short));
                return Ok(());
            }
        };
        if let Some(why) = self.plow_stopped() {
            anyhow::bail!(
                "plow:{command}: the plow cannot drive: {why} (it drives in November, December and January, HEXCODE_MONTH in a development build, with Snow on, in a window that can be seen)"
            );
        }
        let band = self.plow_band();
        if band.pixel().is_none() {
            anyhow::bail!(
                "plow:{command}: the plow cannot drive: the band under the windows is {:.1} points high and it needs {:.1}",
                band.room / band.scale,
                band.needs() / band.scale,
            );
        }
        self.settling
            .plow
            .send(Instant::now(), self.snow.clock(), held);
        Ok(())
    }

    /// For tests: a plow falls due now, whatever the weather, and sets
    /// out when it is its turn. Says why not, if it cannot drive.
    pub(super) fn book_plow(&mut self, now: Instant) -> std::result::Result<(), String> {
        if let Some(why) = self.plow_stopped() {
            return Err(format!("the plow cannot drive: {why}"));
        }
        if !drift::falling(self.snow.clock()) {
            return Err("the plow cannot drive: no frame has let the snow fall yet".to_owned());
        }
        let band = self.plow_band();
        if band.pixel().is_none() {
            return Err(format!(
                "the plow cannot drive: the band under the windows is {:.1} points high and it needs {:.1}",
                band.room / band.scale,
                band.needs() / band.scale,
            ));
        }
        let turns = &mut self.turns.turns;
        self.settling.plow.book(now, self.snow.clock(), turns);
        Ok(())
    }

    /// What the drift and the plow are doing, in two lines, for
    /// diagnostics: how much lies now, how much of it the last frame drew
    /// (a frame drawn before the snow was put elsewhere drew what lay
    /// then), and what it has cost so far, in times it was worked out and
    /// in what was put into its pictures; and where the plow is, when it
    /// is due, or why there is neither.
    pub(super) fn describe_drift(&self) -> [String; 2] {
        let stopped = self.plow_stopped();
        let clock = self.snow.clock();
        let settling = &self.settling;
        let plow = settling
            .plow
            .describe(Instant::now(), clock, stopped, self.plow_band());
        if let Some(why) = stopped {
            return [format!("drift: none: {why}"), plow];
        }
        let cleared = settling.plow.cleared(clock);
        let lies = drift::Settled::default().lies(clock, cleared.since, cleared.before);
        let room = (
            self.window_room(),
            self.bottom_lie().map_or(0, |lie| lie.deepest),
        );
        let shown = |stretch: &Stretch| stretch.drawn.borrow().shown();
        let on_windows = settling.windows.iter().map(shown);
        let (windows, highest) = on_windows.fold((0, 0), |(count, highest), (high, _)| {
            (count + 1, highest.max(high))
        });
        let (bottom, covered) = settling.bottom.as_ref().map_or((0, 0), shown);
        let columns = self.bottom_lie().map_or(0, |lie| lie.columns);
        let written = settling.written.get();
        let drift = format!(
            "{}; the last frame drew: {windows} {} up to {highest} high, the bottom up to {bottom} high in {covered} of {columns} columns; worked out {} times, pictures written {} times, {} bytes in all",
            drift::describe(lies, cleared.reach, room),
            if windows == 1 { "window" } else { "windows" },
            settling.settled.reckoned(),
            written.times,
            written.bytes,
        );
        [drift, plow]
    }

    /// What the snow is doing, for the pet's winter lines: none while it
    /// does not snow or the window cannot be seen. How much lies is as the
    /// last frame worked it out, and the bank along the bottom as high as
    /// it was drawn then: where the plow has cleared part of it, the lower
    /// part.
    pub(super) fn pet_snow(&self) -> Option<pet::Snow> {
        if !self.snowing() || !self.window_visible {
            return None;
        }
        let settling = &self.settling;
        let lies = settling.lies;
        let bottom = self.bottom_lie().filter(|_| settling.bottom.is_some());
        let (bank, room) = bottom.map_or((0.0, 0), |lie| {
            let lying = match lie.behind(settling.reach(self.viewport.0)) {
                0 => lies.ahead,
                all if all == lie.columns => lies.behind,
                _ => lies.behind.min(lies.ahead),
            };
            (drift::bank(lying, lie.deepest), lie.deepest)
        });
        let height = self.viewport.1 as f32 / self.scale;
        Some(pet::Snow::of(
            self.snow.clock(),
            height,
            lies.all,
            bank,
            room,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window of 1300 by 800 points at two pixels to a point, and the
    /// band under its sessions' windows: sixty-two pixels high.
    const BAND: plow::Band = plow::Band {
        viewport: (2600, 1600),
        room: 62.0,
        scale: 2.0,
    };

    /// When the first storm of seed 1 ends, and when the plow sets out
    /// after it.
    fn storm() -> (f64, f64) {
        plow::next(&snow::Clock::at(1, 0.0)).unwrap()
    }

    fn patch(from: (f32, f32), to: (f32, f32)) -> snow::Patch {
        snow::Patch { from, to }
    }

    #[test]
    fn the_plow_is_stopped_by_the_first_thing_that_stops_the_snow() {
        // In season, with the snow on, in a window that can be seen:
        // nothing does.
        assert_eq!(plow_stopped(true, true, true), None);
        for (season, snow, seen, why) in [
            (false, true, true, "it is not the season"),
            (true, false, true, "Snow is off"),
            (true, true, false, "the window cannot be seen"),
            // More than one thing: the season before the setting, either
            // before the window.
            (false, false, false, "it is not the season"),
            (true, false, false, "Snow is off"),
        ] {
            assert_eq!(plow_stopped(season, snow, seen), Some(why));
        }
    }

    #[test]
    fn a_snowballs_track_is_bare_where_it_rolled_and_only_its_moving_end_is_made_again() {
        let lie = drift::Lie::along_the_bottom((2600, 1600), 62.0, 2.0).unwrap();
        let asked = |tracks: Vec<(Range<usize>, f64)>| Asked {
            lie,
            lying: (2.8, 2.8),
            cleared: 650,
            near: Vec::new(),
            tracks,
        };
        let mut drawn = Drawn::default();
        assert_eq!(drawn.ask(asked(Vec::new())), Some(0..650));
        // In its track, what has fallen since it rolled there: nothing at
        // first, and the rest of the bank as it was.
        let rolling = asked(vec![(0..100, 0.0)]);
        assert_eq!(rolling.lying(99), 0.0);
        assert_eq!(rolling.lying(100), 2.8);
        assert_eq!(drawn.ask(rolling), Some(0..101));
        assert!(drawn.heights[..100].iter().all(|high| *high == 0));
        assert!(drawn.heights[100..].iter().any(|high| *high > 0));
        // As it rolls on, only the columns it has passed since, and the
        // one either side.
        assert_eq!(drawn.ask(asked(vec![(0..103, 0.0)])), Some(99..104));
        assert_eq!(drawn.ask(asked(vec![(0..103, 0.0)])), None);
        // Going the other way, the same at its other end.
        assert_eq!(
            tracks_moved(&[(500..650, 0.0)], &[(497..650, 0.0)]),
            Some(497..500)
        );
        // As snow falls in it, all of it is worked out again (and where
        // less lies than in it, what lies there is the less).
        let filling = asked(vec![(0..103, 0.4)]);
        assert_eq!(filling.lying(50), 0.4);
        assert_eq!(
            tracks_moved(&[(0..103, 0.0)], &[(0..103, 0.4)]),
            Some(0..103)
        );
        assert!(drawn.ask(filling).is_some());
        assert!(drawn.heights[..103].iter().any(|high| *high > 0));
        // Forgotten, the bank is whole again there.
        assert!(drawn.ask(asked(Vec::new())).is_some());
        let mut whole = Drawn::default();
        whole.ask(asked(Vec::new()));
        assert_eq!(drawn.heights, whole.heights);
    }

    #[test]
    fn of_a_picture_only_the_columns_that_change_are_made_again() {
        let lie = drift::Lie::along_the_bottom((2600, 1600), 62.0, 2.0).unwrap();
        let asked = |lying: (f64, f64), cleared: usize, near: &[snow::Patch]| Asked {
            lie,
            lying,
            cleared,
            near: near.to_vec(),
            tracks: Vec::new(),
        };
        // What is in the picture is always what was last asked for: each
        // column as high as it stands when so much lies, in whole pixels.
        let right = |drawn: &Drawn| {
            let asked = drawn.asked.as_ref().unwrap();
            (0..lie.columns).all(|index| {
                let stands = lie.stands(index, asked.lying(index), &asked.near);
                drawn.stands[index] == stands as f32
                    && drawn.heights[index] == drift::height(stands)
            })
        };
        // A new picture has nothing in it, and while nothing lies there
        // nothing is put into it.
        let mut drawn = Drawn::default();
        assert_eq!(drawn.ask(asked((0.0, 0.0), 0, &[])), None);
        assert!(drawn.bare() && drawn.shown() == (0, 0));
        // A storm's bank (so much lying, an ordinary fall leaving 1):
        // all of it, once. Asked for again, nothing.
        assert_eq!(drawn.ask(asked((0.0, 2.8), 0, &[])), Some(0..650));
        assert_eq!(drawn.ask(asked((0.0, 2.8), 0, &[])), None);
        assert!(!drawn.bare() && drawn.shown().1 == 650 && right(&drawn));
        let whole = drawn.heights.clone();
        // The plow comes: of the picture, only the columns its blade
        // has passed since the last frame and the one either side of
        // them. A frame in which it has not got to the next column makes
        // nothing again.
        assert_eq!(drawn.ask(asked((0.0, 2.8), 1, &[])), Some(0..2));
        assert_eq!(drawn.ask(asked((0.0, 2.8), 3, &[])), Some(0..4));
        assert_eq!(drawn.ask(asked((0.0, 2.8), 3, &[])), None);
        assert_eq!(drawn.ask(asked((0.0, 2.8), 4, &[])), Some(2..5));
        assert_eq!(drawn.ask(asked((0.0, 2.8), 200, &[])), Some(3..201));
        assert!(drawn.heights[..200].iter().all(|high| *high == 0));
        assert_eq!(drawn.heights[200..], whole[200..]);
        assert!(right(&drawn));
        // (Put back a little, for a picture: those columns again.)
        assert_eq!(drawn.ask(asked((0.0, 2.8), 198, &[])), Some(197..201));
        assert_eq!(drawn.heights[198..], whole[198..]);
        // The snow a hair deeper, which makes no column higher: nothing.
        assert_eq!(drawn.ask(asked((0.0, 2.8001), 198, &[])), None);
        // Deeper so that some columns are a pixel higher: from the first
        // of those to the last, and none that the plow has cleared.
        let grown = drawn.ask(asked((0.0, 2.95), 198, &[])).unwrap();
        assert!(grown.start >= 197 && grown.end <= 650 && grown.len() > 50);
        assert!(right(&drawn));
        // A label comes to be over fifty of its columns: those, which now
        // stop short of it, and the one either side.
        let label = lie.near(&[patch((1000.0, 1552.0), (1200.0, 1580.0))]);
        assert_eq!(label.len(), 1);
        assert_eq!(drawn.ask(asked((0.0, 2.95), 198, &label)), Some(249..301));
        assert!(drawn.heights[250..300].iter().all(|high| *high <= 4));
        assert!(right(&drawn));
        assert_eq!(drawn.ask(asked((0.0, 2.95), 198, &label)), None);
        // The same bank a little lower in the window (the window was
        // made taller): the picture is the same, and only goes
        // elsewhere.
        let moved = Asked {
            lie: drift::Lie {
                foot: 1700.0,
                ..lie
            },
            lying: (0.0, 2.95),
            cleared: 198,
            near: Vec::new(),
            tracks: Vec::new(),
        };
        let was = drawn.ask(asked((0.0, 2.95), 198, &[]));
        assert_eq!(was, Some(249..301));
        assert_eq!(drawn.ask(moved), None);
        // Across, and what it left melted: bare again.
        assert!(drawn.ask(asked((0.0, 0.0), 650, &[])).is_some());
        assert!(drawn.bare());
    }

    #[test]
    fn a_frame_is_asked_for_only_while_the_plow_is_crossing() {
        let (ends, moment) = storm();
        let at = |fallen: f64| snow::Clock::at(1, fallen);
        let mut settling = Settling::default();
        let mut now = Instant::now();
        // All through the storm, while the drift builds, and until the
        // plow's moment, second by second: the settled snow asks for
        // nothing.
        let mut fallen = ends - 700.0;
        while fallen < moment - 0.5 {
            assert_eq!(settling.tend(now, None, &at(fallen), Some(BAND)), None);
            assert_eq!(settling.plow_look, None);
            fallen += 1.0;
            now += Duration::from_secs(1);
        }
        assert!(settling.falling && settling.lies.all > 2.0);
        // The plow sets out: from then until it is across, a frame each
        // time it has moved, and at no other time.
        let began = now;
        let mut next = settling.tend(now, None, &at(moment), Some(BAND));
        assert!(next.is_some());
        let mut frames = 0;
        while let Some(due) = next {
            assert!(due > now && settling.plow_look.is_some());
            frames += 1;
            now = due;
            let fallen = moment + now.duration_since(began).as_secs_f64();
            next = settling.tend(now, None, &at(fallen), Some(BAND));
        }
        assert_eq!(now.duration_since(began).as_secs(), 18);
        assert_eq!(settling.plow_look, None);
        // (It passes 680 of its own pixels on the way, under forty in a
        // second, which is fewer than a screen draws frames: so a frame
        // for each of them, and no more.)
        assert!((640..=682).contains(&frames), "{frames}");
        // Afterwards, while what is left melts: nothing again.
        for sec in 0..900 {
            now += Duration::from_secs(1);
            let clock = at(moment + 18.0 + f64::from(sec));
            assert_eq!(settling.tend(now, None, &clock, Some(BAND)), None);
        }
        // Kept somewhere for a picture, it asks for nothing either.
        settling.plow.send(now, &at(100.0), Some(0.4));
        assert_eq!(settling.tend(now, None, &at(100.0), Some(BAND)), None);
        assert!(settling.plow_look.is_some());
    }

    #[test]
    fn while_it_does_not_snow_nothing_is_worked_out_and_nothing_kept() {
        // Out of season, with Snow off or in a window that cannot be
        // seen there is no band for the plow: through a storm, the
        // plow's moment and the minutes after, the weather is not asked
        // how much lies, there are no pictures, nothing is put into one
        // and no frame is asked for.
        let (ends, moment) = storm();
        let at = |fallen: f64| snow::Clock::at(1, fallen);
        let now = Instant::now();
        let mut settling = Settling::default();
        for sec in 0..1500 {
            let clock = at(ends - 700.0 + f64::from(sec));
            assert_eq!(settling.tend(now, None, &clock, None), None, "{sec}");
            assert!(!settling.falling);
            assert_eq!(settling.settled.reckoned(), 0);
            assert!(settling.bottom.is_none() && settling.windows.is_empty());
            assert!(settling.plow_view.is_none() && settling.plow_look.is_none());
            assert_eq!(settling.written.get(), Written::default());
        }
        // When it snows, how much lies is worked out once for each step
        // of the snow, not once a frame: ten seconds of frames, three
        // times or four.
        for frame in 0..600 {
            let clock = at(1000.0 + f64::from(frame) / 60.0);
            settling.tend(now, None, &clock, Some(BAND));
        }
        assert!(settling.falling);
        let reckoned = settling.settled.reckoned();
        assert!((3..=4).contains(&reckoned), "{reckoned}");
        // The snow is turned off while the plow crosses: the plow is
        // over, and nothing is left to draw.
        assert!(settling.tend(now, None, &at(moment), Some(BAND)).is_some());
        assert!(settling.plow_look.is_some());
        assert_eq!(settling.tend(now, None, &at(moment), None), None);
        assert!(!settling.falling && settling.plow_look.is_none());
        let reckoned = settling.settled.reckoned();
        assert_eq!(settling.tend(now, None, &at(moment + 50.0), None), None);
        assert_eq!(settling.settled.reckoned(), reckoned);
    }

    fn cell(scale: f32, larger: f32) -> crate::font::CellMetrics {
        let by = scale * larger;
        crate::font::CellMetrics {
            width: (8.0 * by) as u32,
            height: (17.0 * by) as u32,
            baseline: 13.0 * by,
            underline_y: 14.5 * by,
            strike_y: 9.0 * by,
            stroke: by,
        }
    }

    #[test]
    fn the_plow_is_held_to_the_band_under_the_windows_whatever_the_window() {
        let now = Instant::now();
        let clock = snow::Clock::at(1, 500.0);
        let (mut driven, mut left) = (0, 0);
        for scale in [1.0f32, 1.5, 2.0] {
            for points in [
                (420.0, 300.0),
                (900.0, 560.0),
                (1300.0, 800.0),
                (1500.0, 950.0),
                (2560.0, 1440.0),
                (3000.0, 620.0),
            ] {
                let viewport = ((points.0 * scale) as u32, (points.1 * scale) as u32);
                let height = viewport.1 as f32;
                for (inset, columns, larger) in [
                    (0.0, 1, 1.0),
                    (28.0, 1, 1.0),
                    (0.0, 2, 1.0),
                    (28.0, 2, 1.6),
                    (0.0, 1, 1.6),
                ] {
                    let l =
                        Layout::new(viewport, scale, inset * scale, cell(scale, larger), columns);
                    let windows = l.centers.map(|(x, y)| {
                        let half = (l.tile.0 / 2.0, l.tile.1 / 2.0);
                        patch((x - half.0, y - half.1), (x + half.0, y + half.1))
                    });
                    let lowest = windows[0].to.1.max(windows[1].to.1);
                    // The button under the stack, well up the window and
                    // at its lowest, under a full stack, twenty-four
                    // points over the bottom edge; and, as no layout has
                    // it, something lower still.
                    let full = height - (14.0 * scale).round() - (10.0 * scale).round();
                    let what = format!("{viewport:?} at {scale}, {inset} {columns} {larger}");
                    for (button, as_laid_out) in [
                        (0.0, true),
                        (full, true),
                        (height - 16.0 * scale, false),
                        (height - 8.0 * scale, false),
                    ] {
                        let band = band_under(&l, viewport, scale, button);
                        let over = lowest.max(button);
                        assert_eq!(band.room, height - over, "{what}");
                        let fixed = [
                            windows[0],
                            windows[1],
                            patch((20.0, button - 30.0), (200.0, button)),
                        ];
                        for along in [0.0, 0.2, 0.5, 0.83, 1.0] {
                            let mut plow = plow::Plow::default();
                            plow.send(now, &clock, Some(along));
                            let Some(look) = plow.look(now, band) else {
                                // No room: it is the lowest of them, and
                                // only that one.
                                assert!(band.room < band.needs(), "{what}");
                                assert_eq!(button, height - 8.0 * scale, "{what}");
                                left += 1;
                                continue;
                            };
                            // On the bottom edge, all of it under the
                            // windows and the button, and over none.
                            let ((_, top), (wide, high)) = look.place();
                            assert_eq!(top + high, height, "{what}");
                            assert!(top > over, "{what}: {look:?}");
                            assert!(!in_the_way(&look, &fixed), "{what}");
                            // As the window is laid out, it is as large
                            // as the snow's pixels make it.
                            let usual = (2.0 * scale).round();
                            if as_laid_out {
                                assert_eq!((wide, high), (30.0 * usual, 11.0 * usual), "{what}");
                            }
                            let least = (usual / 2.0).ceil();
                            assert!(wide <= 30.0 * usual && wide >= 30.0 * least);
                            driven += 1;
                        }
                    }
                    // Where there is no room, its moment comes and it
                    // does not drive: nothing is drawn, nothing asked
                    // for, and none of the bottom is cleared.
                    let low = band_under(&l, viewport, scale, height - 8.0 * scale);
                    let (_, moment) = storm();
                    let then = snow::Clock::at(1, moment + 0.1);
                    let mut plow = plow::Plow::default();
                    assert_eq!(plow.tend(now, None, &then, Some(low)), None, "{what}");
                    assert_eq!(plow.look(now, low), None);
                    assert_eq!(plow.cleared(&then).reach, 0.0);
                }
            }
        }
        assert_eq!((driven, left), (3 * 6 * 5 * 3 * 5, 3 * 6 * 5 * 5));
    }

    #[test]
    fn what_stands_in_the_window_is_where_its_tile_is_drawn() {
        let viewport = (2600, 1600);
        let tile = |center: (f32, f32), size: (f32, f32)| {
            TileParams::plain(
                Vec3::new(center.0, center.1, 0.0),
                Vec2::new(size.0, size.1),
            )
        };
        // A label, a button, a session's window: all of each, to the
        // pixel.
        let tag = tile((498.0, 1566.0), (176.0, 28.0));
        assert_eq!(
            stands(viewport, &tag),
            Some(patch((410.0, 1552.0), (586.0, 1580.0)))
        );
        let window = tile((1500.0, 800.0), (2000.0, 1300.0));
        assert_eq!(
            stands(viewport, &window),
            Some(patch((500.0, 150.0), (2500.0, 1450.0)))
        );
        // Of one cut off at the edge of a scrolled stack, what is drawn.
        let cut = TileParams {
            clip: Some((120.0, 1560.0)),
            ..tag
        };
        assert_eq!(
            stands(viewport, &cut),
            Some(patch((410.0, 1552.0), (586.0, 1560.0)))
        );
        let gone = TileParams {
            clip: Some((0.0, 1500.0)),
            ..tag
        };
        assert_eq!(stands(viewport, &gone), None);
        // Nothing of one that cannot be seen at all.
        let faded = TileParams {
            opacity: 0.0,
            ..tag
        };
        assert_eq!(stands(viewport, &faded), None);
        // A window on its way in, set back from the screen: what it
        // covers there, which is less than it will at rest and around
        // the same middle.
        let back = TileParams {
            center: Vec3::new(1300.0, 800.0, -900.0),
            ..window
        };
        let covers = stands(viewport, &back).unwrap();
        assert!(covers.from.0 > 500.0 && covers.to.0 < 2500.0, "{covers:?}");
        assert!(covers.from.1 > 150.0 && covers.to.1 < 1450.0, "{covers:?}");
        let middle = (
            (covers.from.0 + covers.to.0) / 2.0,
            (covers.from.1 + covers.to.1) / 2.0,
        );
        assert!((middle.0 - 1300.0).abs() < 1.0 && (middle.1 - 800.0).abs() < 1.0);
        // The plow half-way along the band is under the window and over
        // none of it; a tag in the band where the plow is would be in
        // its way, and one further along is not.
        let mut plow = plow::Plow::default();
        plow.send(Instant::now(), &snow::Clock::at(1, 500.0), Some(0.5));
        let look = plow.look(Instant::now(), BAND).unwrap();
        assert_eq!(look.place(), ((1240.0, 1556.0), (120.0, 44.0)));
        let window = patch((500.0, 150.0), (2500.0, 1538.0));
        assert!(!in_the_way(&look, &[window]));
        assert!(!in_the_way(&look, &[]));
        let under = patch((1300.0, 1552.0), (1476.0, 1580.0));
        assert!(in_the_way(&look, &[window, under]));
        let beyond = patch((1360.0, 1552.0), (1536.0, 1580.0));
        assert!(!in_the_way(&look, &[window, beyond]));
        // A window lower than it should be is in its way too.
        assert!(in_the_way(
            &look,
            &[patch((500.0, 150.0), (2500.0, 1557.0))]
        ));
    }

    #[test]
    fn a_plow_step_says_what_it_wants_or_is_a_mistake() {
        assert_eq!(plow_order("go").unwrap(), PlowOrder::Go);
        assert_eq!(plow_order("off").unwrap(), PlowOrder::Off);
        assert_eq!(plow_order("at:0.5").unwrap(), PlowOrder::At(0.5));
        assert_eq!(plow_order("at:0").unwrap(), PlowOrder::At(0.0));
        // Two seconds short of its moment unless it is said how many,
        // and none at all is the moment itself.
        assert_eq!(plow_order("due").unwrap(), PlowOrder::Due(2.0));
        assert_eq!(plow_order("due:30.5").unwrap(), PlowOrder::Due(30.5));
        assert_eq!(plow_order("due:0").unwrap(), PlowOrder::Due(0.0));
        for mistake in [
            "",
            "fly",
            "at",
            // Nowhere along the way.
            "at:nan",
            "at:NaN",
            "at:inf",
            "at:-inf",
            "at:half",
            // After its moment the plow does not come.
            "due:-5",
            "due:-0.001",
            "due:nan",
            "due:inf",
            "due:soon",
            // More than the step takes.
            "go:x",
            "go:",
            "off:x",
            "at:0.5:x",
            "due:5:x",
        ] {
            assert!(plow_order(mistake).is_err(), "plow:{mistake}");
        }
        let said = plow_order("at:nan").unwrap_err().to_string();
        assert!(said.contains("must be a number"), "{said}");
        let said = plow_order("due:-5").unwrap_err().to_string();
        assert!(said.contains("after its moment no plow comes"), "{said}");
    }

    #[test]
    fn the_bank_passes_behind_the_button_and_the_tag_keeps_clear_of_the_rest_and_does_not_move_for_what_flies_past()
     {
        // The foot of a window of 1300 by 800 points with a full stack, in
        // the order it is drawn: the label of the last preview, the button
        // under the stack, the focused window, the tag under it, and a
        // label in the strip beside the tag, whatever it may be.
        let label = patch((68.0, 1420.0), (300.0, 1447.0));
        let button = patch((68.0, 1484.0), (620.0, 1552.0));
        let window = patch((680.0, 120.0), (2572.0, 1527.0));
        let tag = patch((692.0, 1537.0), (868.0, 1564.0));
        let note = patch((1000.0, 1540.0), (1300.0, 1566.0));
        let stood = [
            Some(label),
            Some(button),
            Some(window),
            Some(tag),
            Some(note),
        ];
        // The button's corners are sixteen pixels round and the tag's
        // eight: of each, the bank keeps clear of that much of the top.
        let (behind_button, behind_tag) = (Role::Hides { brow: 16.0 }, Role::Hides { brow: 8.0 });
        let roles = [
            Role::Stands,
            behind_button,
            Role::Stands,
            behind_tag,
            Role::Stands,
        ];
        let brow = |of: snow::Patch, brow: f32| patch(of.from, (of.to.0, of.from.1 + brow));
        let clear = kept_clear(&stood, &roles);
        assert_eq!(
            clear,
            [label, brow(button, 16.0), window, brow(tag, 8.0), note]
        );
        // Told that all of it stands, it keeps clear of all there is.
        assert_eq!(kept_clear(&stood, &[Role::Stands; 5]).len(), 5);

        // The bank a storm leaves, by how much lies.
        let lie = drift::Lie::along_the_bottom((2600, 1600), 73.0, 2.0).unwrap();
        let heights = |stood: &[Option<snow::Patch>], roles: &[Role]| {
            let mut drawn = Drawn::default();
            drawn.ask(Asked {
                lie,
                lying: (3.8, 3.8),
                cleared: 0,
                near: lie.near(&kept_clear(stood, roles)),
                tracks: Vec::new(),
            });
            drawn.heights
        };
        // (The columns any of which is under a thing: each is four
        // pixels of the screen wide.)
        let under = |patch: &snow::Patch| {
            (patch.from.0 / 4.0).floor() as usize..(patch.to.0 / 4.0).ceil() as usize
        };
        let free = heights(&[], &[]);
        let bank = heights(&stood, &roles);
        // Behind the button, whose top is far above the band, it is as
        // high as where nothing is, and so it is under the window beyond
        // the label; it has come up behind the button and the tag, and
        // still stops short of the label and is on no window.
        let beyond = under(&note).end..under(&window).end;
        for columns in [under(&button), beyond] {
            assert_eq!(bank[columns.clone()], free[columns]);
        }
        assert!(lie.reaches(&bank, &button) && lie.reaches(&bank, &tag));
        assert!(!lie.reaches(&bank, &note) && !lie.reaches(&bank, &window));
        let stopped = &bank[under(&note)];
        assert!(stopped.iter().all(|high| *high <= 8) && stopped.contains(&8));
        assert!(free[under(&note)].iter().all(|high| *high > 8));
        // Behind the tag it is high, but nothing of it shows over the tag
        // or in the round of its corners: the tag's top is sixty-three
        // pixels over the bottom, its corners have done rounding at
        // fifty-five, and no column behind it is higher than thirteen of
        // the snow's pixels, fifty-two. With nothing there, some of those
        // columns would be: up to the window's edge, crumbs over the tag.
        let behind = &bank[under(&tag)];
        assert!(behind.iter().all(|high| *high <= 13), "{behind:?}");
        assert!(behind.contains(&13) && behind.iter().all(|high| *high >= 6));
        assert!(free[under(&tag)].iter().any(|high| *high > 15));
        // Beside the tag it is as high as anywhere.
        let beside = under(&tag).end..under(&note).start;
        assert_eq!(bank[beside.clone()], free[beside]);

        // A window on its way out of the stack crosses the button and the
        // band: it has no say. The bank is column for column what it was.
        // So it is with a preview dragged down over the button, and with
        // all that goes with either.
        let crossing = patch((300.0, 1300.0), (900.0, 1570.0));
        let dragged = patch((60.0, 1400.0), (300.0, 1590.0));
        let stood = [
            Some(label),
            Some(dragged),
            Some(button),
            Some(crossing),
            Some(window),
            Some(tag),
            Some(note),
        ];
        let roles = [
            Role::Stands,
            Role::Passes,
            behind_button,
            Role::Passes,
            Role::Stands,
            behind_tag,
            Role::Stands,
        ];
        assert_eq!(kept_clear(&stood, &roles), clear);
        assert_eq!(heights(&stood, &roles), bank);
        // (Were they taken to stand there, the bank would sink under
        // them: that is what it must not do.)
        let sunk = heights(&stood, &[Role::Stands; 7]);
        assert!(sunk[under(&crossing)].iter().all(|high| *high <= 7));
        assert_ne!(sunk, bank);
        // What nothing is drawn of is nothing to it, whatever it is.
        let stood = [None, Some(window), None];
        let roles = [behind_button, Role::Stands, Role::Passes];
        assert_eq!(kept_clear(&stood, &roles), [window]);
        // Words it passes behind, which have no corners: it keeps clear
        // of their upper edge and of no more.
        let title = patch((412.0, 78.0), (760.0, 108.0));
        let edge = kept_clear(&[Some(title)], &[Role::Hides { brow: 0.0 }]);
        assert_eq!(edge, [patch((412.0, 78.0), (760.0, 78.0))]);
        // (And a brow is never more than the thing.)
        let low = kept_clear(&[Some(title)], &[Role::Hides { brow: 500.0 }]);
        assert_eq!(low, [title]);
    }

    #[test]
    fn what_is_drawn_again_over_the_snow_is_drawn_in_two_parts_that_share_no_row() {
        // The band the bank can be in, at the bottom of a window 1600
        // pixels high: from 1528 down. A tile kept to no rows in
        // particular is parted there.
        let band = (1528.0, 1600.0);
        assert_eq!(
            parted(None, band, 1600.0),
            ((0.0, 1528.0), (1528.0, 1600.0))
        );
        // One that is kept to some rows already (a preview at the edge
        // of a stack that scrolls) keeps to them in both parts.
        let (outside, within) = parted(Some((900.0, 1560.0)), band, 1600.0);
        assert_eq!((outside, within), ((900.0, 1528.0), (1528.0, 1560.0)));
        // One with nothing in the band has nothing drawn again, and one
        // wholly in it nothing left where it was.
        let (outside, within) = parted(Some((200.0, 1500.0)), band, 1600.0);
        assert_eq!(outside, (200.0, 1500.0));
        assert_eq!(within.0, within.1);
        let (outside, within) = parted(Some((1540.0, 1580.0)), band, 1600.0);
        assert_eq!(outside.0, outside.1);
        assert_eq!(within, (1540.0, 1580.0));
        // A band at the top of the window: what is outside it is below.
        let (outside, within) = parted(None, (0.0, 116.0), 1600.0);
        assert_eq!((outside, within), ((116.0, 1600.0), (0.0, 116.0)));
        // Whatever the rows and the band: the two parts have no row in
        // common, and between them are all the rows there were. (Rows are
        // whole, as the drawing takes them.)
        let rows = |(top, bottom): (f32, f32)| (top as u32..bottom as u32).collect::<Vec<u32>>();
        for clip in [
            None,
            Some((0.0, 1600.0)),
            Some((-40.0, 700.4)),
            Some((1527.6, 1528.4)),
            Some((1500.5, 1900.0)),
            Some((1590.0, 1590.0)),
            Some((1700.0, 1800.0)),
        ] {
            for band in [(1528.0, 1600.0), (1543.0, 1600.0), (0.0, 116.0), (0.0, 0.0)] {
                let (outside, within) = parted(clip, band, 1600.0);
                let whole = parted(clip, (0.0, 0.0), 1600.0).0;
                let mut both = rows(outside);
                both.extend(rows(within));
                both.sort_unstable();
                assert_eq!(both, rows(whole), "{clip:?} {band:?}");
            }
        }

        // A window flying past, its lower edge at 1570, which is in the
        // band: what is drawn over the bank is the window from the band's
        // top to that edge. Its shadow below the edge stays under the
        // snow, with what of the window is over the band.
        let window = TileParams {
            radius: 20.0,
            shadow: 1.0,
            glow_radius: 60.0,
            ..TileParams::plain(Vec3::new(600.0, 1400.0, -80.0), Vec2::new(900.0, 560.0))
        };
        let (under, over) = drawn_over(None, Some(1569.6), band, 1600.0).unwrap();
        assert_eq!(over, (1528.0, 1570.0));
        assert_eq!(under, [(0.0, 1528.0), (1570.0, 1600.0)]);
        // A tile with nothing round it (a tag, a button) is drawn over
        // the bank in all the rows of the band it is in.
        let (under, over) = drawn_over(Some((1537.0, 1564.0)), None, band, 1600.0).unwrap();
        assert_eq!(over, (1537.0, 1564.0));
        assert!(under.iter().all(|rows| rows.0 == rows.1));
        // A window at rest, its lower edge just over the band: nothing
        // of it is drawn again, and so its shadow is never on the snow.
        // Nor is anything of a tile that is not in the band at all.
        assert_eq!(drawn_over(None, Some(1527.0), band, 1600.0), None);
        assert_eq!(drawn_over(None, Some(1527.6), band, 1600.0), None);
        assert_eq!(drawn_over(Some((0.0, 1500.0)), None, band, 1600.0), None);
        // As the edge of a window going up comes out of the band, what is
        // drawn again of it goes to nothing row by row: nothing comes or
        // goes at once.
        let mut was = 73.0;
        for edge in (1520..=1600).rev() {
            let again = drawn_over(None, Some(edge as f32), band, 1600.0);
            let rows = again.map_or(0.0, |(_, over)| over.1 - over.0);
            assert!(was - rows <= 1.0 && rows <= was, "{edge}");
            was = rows;
        }
        assert_eq!(was, 0.0);
        // Whatever of it is where, all the parts between them are all its
        // rows, and no two have a row in common.
        for clip in [None, Some((900.0, 1590.0)), Some((1540.0, 1560.0))] {
            for body in [None, Some(1400.0), Some(1545.5), Some(1580.0), Some(1700.0)] {
                let whole = rows(parted(clip, (0.0, 0.0), 1600.0).0);
                let Some((under, over)) = drawn_over(clip, body, band, 1600.0) else {
                    continue;
                };
                let mut all = rows(over);
                all.extend(rows(under[0]));
                all.extend(rows(under[1]));
                all.sort_unstable();
                assert_eq!(all, whole, "{clip:?} {body:?}");
            }
        }

        // That window as a frame draws it: kept out of the band and to
        // what is under its edge where it was, and to the rest after the
        // snow.
        let ([outside, below], within) = drawn_over(None, Some(1569.6), band, 1600.0).unwrap();
        let kept = |rows: (f32, f32)| TileParams {
            clip: Some(rows),
            ..window
        };
        let frame = [
            (7, kept(outside)),
            (7, kept(below)),
            (3, window),
            (7, kept(within)),
        ];
        assert!(drawn_once(&frame, 1600));
        // Not so if the two share a row: there its shadow would be laid
        // on twice.
        let frame = [(7, kept(outside)), (7, kept((1527.0, 1600.0)))];
        assert!(!drawn_once(&frame, 1600));
        assert!(!drawn_once(&[(7, window), (7, kept(within))], 1600));
        // Nor if the second looks any other than the first: a tile's look
        // is written once, and both would be drawn as the second.
        for other in [
            TileParams {
                dim: 0.2,
                ..kept(within)
            },
            TileParams {
                opacity: 0.5,
                ..kept(within)
            },
            TileParams {
                fill: [1.0, 1.0, 1.0, 0.14],
                ..kept(within)
            },
            TileParams {
                center: Vec3::new(601.0, 1400.0, -80.0),
                ..kept(within)
            },
        ] {
            assert!(!drawn_once(&[(7, kept(outside)), (7, other)], 1600));
        }
        // One taken out of where it was (kept to no rows there) and drawn
        // once elsewhere may look as it likes: a title brought forward
        // and darkened is such.
        let moved = TileParams { dim: 0.2, ..window };
        assert!(drawn_once(&[(7, kept((0.0, 0.0))), (7, moved)], 1600));
        // And two different tiles are nothing to each other.
        assert!(drawn_once(&[(7, window), (8, window)], 1600));

        // What a frame is told to keep its tiles to: each of them, by
        // where it is among them, and the rest as they were.
        let mut cuts = Cuts::default();
        cuts.keep(1, [outside, below]);
        cuts.keep(2, [(0.0, 0.0); 2]);
        assert!(cuts.has(1) && cuts.has(2) && !cuts.has(0));
        let tiles = cuts.of(vec![(0, window), (1, window), (2, window)]);
        let clips: Vec<(i32, Option<(f32, f32)>)> =
            tiles.iter().map(|(which, p)| (*which, p.clip)).collect();
        // The second is there twice, where it was, once for each run of
        // rows; the third once, kept to no rows, which is not drawn.
        assert_eq!(
            clips,
            [
                (0, None),
                (1, Some((0.0, 1528.0))),
                (1, Some((1570.0, 1600.0))),
                (2, Some((0.0, 0.0))),
            ]
        );
        // And with what comes after the snow, that is a frame in which
        // nothing is drawn twice.
        let mut frame: Vec<(usize, TileParams)> = tiles
            .iter()
            .map(|(which, p)| (*which as usize, *p))
            .collect();
        frame.push((1, kept(within)));
        frame.push((2, moved));
        assert!(drawn_once(&frame, 1600));
        // A tile is told once what it is kept to.
        cuts.keep(1, [(0.0, 0.0); 2]);
        assert_eq!(
            cuts.of(vec![(0, window), (1, window)])[1].1.clip,
            Some((0.0, 1528.0))
        );
        assert_eq!(Cuts::default().of(vec![(0, window)])[0].1.clip, None);
    }

    #[test]
    fn behind_the_button_under_the_stack_there_is_a_plate_the_colour_of_the_bare_window() {
        // The button under the stack as it is laid out, at rest and with
        // the pointer on it.
        let button = |pointed: bool| TileParams {
            radius: 16.0,
            border_color: [1.0, 1.0, 1.0, if pointed { 0.34 } else { 0.16 }],
            border_width: 2.0,
            icon: Icon::Plus,
            fill: [1.0, 1.0, 1.0, if pointed { 0.14 } else { 0.05 }],
            ..TileParams::plain(Vec3::new(344.0, 1518.0, 0.0), Vec2::new(552.0, 68.0))
        };
        let band = (1528.0, 1600.0);
        for pointed in [false, true] {
            let was = button(pointed);
            // (As it is, nearly all of what is behind it shows.)
            assert!(was.fill[3] < 0.2);
            let plate = plate_behind(&was, band);
            // Nothing shows through the plate, it has no sign and no edge
            // of its own, and it is the colour of the window with nothing
            // in it: the button drawn over it is the button on the bare
            // window, whether it is pointed at or not.
            assert_eq!(plate.fill[3], 1.0);
            assert_eq!(plate.icon, Icon::Blank);
            assert_eq!(
                (plate.border_width, plate.shadow, plate.dim),
                (0.0, 0.0, 0.0)
            );
            for (part, under) in plate.fill[..3].iter().zip(BACKGROUND) {
                assert!((part - f32::from(under) / 255.0).abs() < 1e-6);
            }
            // It is where the button is, a pixel larger all round and as
            // much rounder, and only in the rows the bank can be in.
            assert_eq!(plate.center, was.center);
            assert_eq!(plate.size, Vec2::new(554.0, 70.0));
            assert_eq!((plate.radius, plate.clip), (17.0, Some(band)));
            assert_eq!(plate.opacity, was.opacity);
        }
        // A button that is fading is on a plate as faint.
        let faint = TileParams {
            opacity: 0.3,
            ..button(false)
        };
        assert_eq!(plate_behind(&faint, band).opacity, 0.3);
    }

    #[test]
    fn a_plate_comes_under_the_words_of_a_title_as_the_snow_comes_up_behind_them() {
        // A title's words, by the cells of its line: a name, a dot and a
        // title with a cell between each, and far to the right what the
        // session says of itself.
        let cells = |text: &str| -> Vec<(usize, usize)> {
            text.chars()
                .enumerate()
                .filter(|(_, c)| *c != ' ')
                .map(|(at, _)| (at, 1))
                .collect()
        };
        let line = "storefront · Fix the total     RC · Fable 5.2 · high · 37%·500k";
        assert_eq!(runs(cells(line).into_iter()), [(0, 26), (31, 63)]);
        // One cell between words keeps them in one run, and so do two:
        // no mound of snow stands in so small a gap. Three part them.
        assert_eq!(runs(cells("a b  c").into_iter()), [(0, 6)]);
        assert_eq!(runs(cells("a b   c").into_iter()), [(0, 3), (6, 7)]);
        // So what a session says of itself is on one plate, the mark of
        // what it costs and all, which keeps a cell clear either side.
        let said = "RC ·  credits $0.41  · Fable 5.2 · high · 37%·500k";
        assert_eq!(runs(cells(said).into_iter()), [(0, 50)]);
        // And a title of single letters two cells apart, however many.
        let letters = "a  b  c  d  e  f  g  h  i  j  k  l  m";
        assert_eq!(runs(cells(letters).into_iter()), [(0, 37)]);
        // A wide letter is two cells, in whatever order the cells come.
        assert_eq!(runs([(4, 1), (0, 2), (2, 1)].into_iter()), [(0, 5)]);
        assert_eq!(runs(std::iter::empty()), []);

        // The line the words are in begins ten pixels over the window's
        // edge and is twenty-nine high: its plate is all there once the
        // snow is a fifth of that into it.
        let span = PLATED * 29.0;
        // An ordinary fall, two of the snow's pixels at the most, eight
        // of the screen's: no plate at all.
        for risen in [0.0, 4.0, 8.0, 9.9, 10.0] {
            assert_eq!(plated(risen, 10.0, span), 0.0, "{risen}");
        }
        // As a storm's snow comes up, more of it with every bit, and never
        // much more at once: a twentieth of a pixel, as the snow gains in
        // a step of a storm, is less than a hundredth of the plate.
        let mut was = 0.0;
        for step in 0..400 {
            let risen = 9.0 + step as f32 * 0.05;
            let now = plated(risen, 10.0, span);
            assert!(now >= was && now - was < 0.01, "{risen}: {was} {now}");
            was = now;
        }
        assert_eq!(was, 1.0);
        assert_eq!(plated(10.0 + span, 10.0, span), 1.0);
        assert!((plated(10.0 + span / 2.0, 10.0, span) - 0.5).abs() < 1e-6);
        // Words that are not over the edge at all (a title still on its
        // way up with its window) have none, whatever the snow.
        assert_eq!(plated(28.0, -40.0, span), 0.0);

        // The plate is the colour the bare window has under the shadow
        // of the session's window, with a tag's round corners, where it
        // is asked for; and as much of it as is asked for.
        let shade = shadowed(24.5, 60.0);
        let under = Plate {
            from: (404.0, 77.0),
            to: (828.0, 106.0),
            shade,
            strength: 0.4,
            deep: 12.0,
            gone: 0.0,
        };
        let plate = plate_under(&under, 2.0);
        assert_eq!((plate.icon, plate.clip), (Icon::Blank, None));
        assert_eq!((plate.radius, plate.fill[3]), (8.0, 0.4));
        assert_eq!(plate.center, Vec3::new(616.0, 91.5, 0.0));
        assert_eq!(plate.size, Vec2::new(424.0, 29.0));
        for (part, bare) in plate.fill[..3].iter().zip(BACKGROUND) {
            let bare = f32::from(bare) / 255.0;
            assert!(*part < bare && *part > bare * 0.8, "{part} {bare}");
        }
        // The shadow is what the window's own is there: over a third of
        // what is under it at the window's edge, a tenth where the words
        // are, next to nothing at the top of the row.
        assert!((shadowed(0.0, 60.0) - 0.55 * (-10.8f32 / 21.0).exp()).abs() < 1e-6);
        assert!((0.30..0.36).contains(&shadowed(0.0, 60.0)));
        assert!((0.08..0.12).contains(&shade), "{shade}");
        assert!(shadowed(49.0, 60.0) < 0.04);
        // (At one pixel to a point it is the same shadow, half the size.)
        assert!((shadowed(12.25, 30.0) - shade).abs() < 1e-6);
    }

    /// A plate wanted in full under the words from one place across the
    /// window to another, in the line a title is in, with snow twelve
    /// pixels up behind it.
    fn plate(from: f32, to: f32) -> Plate {
        Plate {
            from: (from, 77.0),
            to: (to, 106.0),
            shade: 0.1,
            strength: 1.0,
            deep: 12.0,
            gone: 0.0,
        }
    }

    /// The plates of a place after a frame that wants `wanted` there:
    /// those with words on them, those going, and whether another frame
    /// is asked for.
    fn after(
        (mut under, mut going): (Vec<Plate>, Vec<Plate>),
        wanted: &[Plate],
        since: Since,
        passed: f32,
    ) -> (Vec<Plate>, Vec<Plate>, bool) {
        let more = laid(&mut under, &mut going, wanted.to_vec(), since, passed);
        (under, going, more)
    }

    #[test]
    fn words_with_snow_behind_them_have_all_of_their_plate_in_the_same_frame() {
        let none = || (Vec::new(), Vec::new());
        let wanted = [plate(400.0, 800.0), plate(900.0, 1000.0)];
        // Where there was none, whatever the frame is the first after:
        // every plate, all of it, and nothing more to draw for it.
        for since in [Since::Ground, Since::Words, Since::Same] {
            let (under, going, more) = after(none(), &wanted, since, 12.0);
            assert_eq!(
                (under.as_slice(), going.len(), more),
                (&wanted[..], 0, false)
            );
        }
        // The title says other words in other places: theirs are there in
        // that frame, in full, whatever there was.
        let other = [plate(400.0, 520.0), plate(1100.0, 1300.0)];
        let (under, _, _) = after((wanted.to_vec(), Vec::new()), &other, Since::Words, 12.0);
        assert_eq!(under, other);
        // Other words in the place the old ones were, or over more than
        // that (a count in the title has gone up): the new plate hides
        // all of the old, which is simply no more. No frame is asked for.
        let longer = [plate(400.0, 830.0), plate(900.0, 1000.0)];
        let (under, going, more) =
            after((wanted.to_vec(), Vec::new()), &longer, Since::Words, 12.0);
        assert_eq!(
            (under.as_slice(), going.len(), more),
            (&longer[..], 0, false)
        );
        // The window is resized, the scale changes, a second window
        // comes up beside the first or goes: the new plates in full at
        // once, and nothing kept of the old ones, going or not, wherever
        // they were.
        let moved = [plate(340.0, 740.0)];
        let old = (wanted.to_vec(), vec![plate(100.0, 300.0)]);
        let (under, going, more) = after(old, &moved, Since::Ground, 12.0);
        assert_eq!(
            (under.as_slice(), going.len(), more),
            (&moved[..], 0, false)
        );
        // The first of a storm's snow to come up behind the words, and
        // all it does after: as much plate as the snow asks for, at
        // once, more or less than before.
        let faint = [Plate {
            strength: 0.04,
            deep: 1.0,
            ..wanted[0]
        }];
        let (under, _, more) = after(none(), &faint, Since::Same, 16.0);
        assert_eq!((under.as_slice(), more), (&faint[..], false));
        for strength in [0.5, 0.52, 1.0, 0.33] {
            let now = [Plate {
                strength,
                ..wanted[0]
            }];
            let (under, going, more) = after((under.clone(), Vec::new()), &now, Since::Same, 16.0);
            assert_eq!((under.as_slice(), going.len(), more), (&now[..], 0, false));
        }
        // (A plate there is nothing of is not kept.)
        let nothing = [Plate {
            strength: 0.0,
            ..wanted[0]
        }];
        assert!(after(none(), &nothing, Since::Same, 16.0).0.is_empty());

        // A title on its way up with its window is faint, and not all
        // of the snow behind it is under its plate yet: as much as there
        // is of the words. They come together, and it is all there when
        // they are. The plate itself is not faint.
        assert_eq!(
            [0.0, 0.25, 0.75, 1.0, -1.0, 3.0].map(short_of_its_words),
            [1.0, 0.75, 0.25, 0.0, 1.0, 0.0]
        );
        let coming = Plate {
            gone: short_of_its_words(0.75),
            ..wanted[0]
        };
        let drawn = plate_under(&coming, 2.0);
        assert_eq!((drawn.fill[3], drawn.clip), (1.0, Some((76.0, 103.0))));
        let (under, going, more) = after(none(), &[coming], Since::Words, 16.0);
        assert_eq!(
            (under.as_slice(), going.len(), more),
            (&[coming][..], 0, false)
        );
        // (And it hides none of what the words before it had, which
        // goes its own way: see below.)
        assert!(!coming.covers(&wanted[0]) && wanted[0].covers(&coming));
    }

    #[test]
    fn only_a_plate_whose_words_have_gone_goes_little_by_little() {
        // The words become shorter: their plate is there in full, and
        // the longer one they had is left over where the layout is as it
        // was. In that frame it is all there still: no snow in one frame
        // where there was none in the last.
        let longer = plate(400.0, 800.0);
        let shorter = [plate(400.0, 640.0)];
        let (mut under, mut going, more) =
            after((vec![longer], Vec::new()), &shorter, Since::Words, 12.0);
        assert_eq!(
            (under.as_slice(), going.as_slice(), more),
            (&shorter[..], &[longer][..], true)
        );
        assert_eq!(plate_under(&going[0], 2.0).clip, None);
        // Then the snow comes up from under it, an eighth of what it hid
        // with every frame fifteen thousandths of a second after the
        // last. It does not fade: there is as much of it as there was,
        // drawn less far down.
        let mut frames = 0;
        let mut foot = 106.0;
        while laid(&mut under, &mut going, shorter.to_vec(), Since::Same, 15.0) {
            frames += 1;
            assert_eq!(under, shorter);
            let (strength, gone) = (going[0].strength, going[0].gone);
            assert_eq!((strength, gone), (1.0, frames as f32 * 15.0 / PLATE_GOES));
            let drawn = plate_under(&going[0], 2.0);
            let (top, now) = drawn.clip.unwrap();
            assert!(top <= 77.0 && foot - now == 1.5, "{foot} {now}");
            assert_eq!((drawn.fill[3], drawn.size), (1.0, Vec2::new(400.0, 29.0)));
            foot = now;
        }
        // After a hundred and twenty it is forgotten, with all the snow
        // it hid to be seen (twelve pixels up from its foot), and no
        // frame is asked for any more.
        assert_eq!((frames, going.len(), foot), (7, 0, 95.5));
        assert!(!laid(
            &mut under,
            &mut going,
            shorter.to_vec(),
            Since::Same,
            12.0
        ));
        assert!(!laid(
            &mut under,
            &mut going,
            shorter.to_vec(),
            Since::Same,
            5000.0
        ));

        // A frame after a long wait counts for a short one: the snow is
        // not there all at once because nothing was drawn for a while.
        let (_, going, more) = after((vec![longer], Vec::new()), &[], Since::Words, 5000.0);
        assert_eq!((going[0].gone, more), (0.0, true));
        let (_, going, more) = after((Vec::new(), going), &[], Since::Same, 5000.0);
        assert!((going[0].gone - PLATE_STEP / PLATE_GOES).abs() < 1e-6 && more);

        // The title is gone and no other has come (its window is on its
        // way into the stack): all its plates go so.
        let both = vec![plate(400.0, 800.0), plate(900.0, 1000.0)];
        let (under, going, more) = after((both.clone(), Vec::new()), &[], Since::Words, 12.0);
        assert_eq!((under.len(), going, more), (0, both.clone(), true));
        // And should a plate of the same words be wanted no more.
        let one = [both[0]];
        let (under, going, _) = after((both.clone(), Vec::new()), &one, Since::Same, 12.0);
        assert_eq!((under.as_slice(), going.as_slice()), (&one[..], &both[1..]));
        // A plate that hid no snow, or of which there was nothing, is
        // not kept to go: there is nothing to come up from under it.
        let bare = Plate {
            deep: 0.0,
            ..both[0]
        };
        let unseen = Plate {
            strength: 0.0,
            ..both[1]
        };
        let (_, going, more) = after((vec![bare, unseen], Vec::new()), &[], Since::Words, 12.0);
        assert_eq!((going.len(), more), (0, false));
        // One that is going is not brought back by words that come where
        // it was: they have their own, and it goes on going under it.
        let half = Plate {
            gone: 0.5,
            ..longer
        };
        let (under, going, more) = after((Vec::new(), vec![half]), &[longer], Since::Words, 12.0);
        assert_eq!(
            (under.as_slice(), going.len(), more),
            (&[longer][..], 1, true)
        );
        assert!((going[0].gone - 0.6).abs() < 1e-6);
    }

    #[test]
    fn no_plate_is_kept_from_one_layout_to_another() {
        // A window's drift, by the window's top edge: the place it is in.
        let lie = |left: f32, top: f32, right: f32, scale: f32| {
            drift::Lie::on_a_window((left, top), right, 20.0, 42.0, scale, 0).unwrap()
        };
        let ground = Ground {
            viewport: (2600, 1600),
            scale: 2.0,
            places: 1,
            lie: lie(424.0, 112.0, 2560.0, 2.0),
        };
        // As it was, with the title saying what it said: nothing is
        // other. Saying something else, or another session's: the words.
        assert_eq!(since(Some(ground), ground, true), Since::Same);
        assert_eq!(since(Some(ground), ground, false), Since::Words);
        // Where no plates were put before, and after every change there
        // can be to where things are (the app's window another size, the
        // scale, a second window beside the first, the window in the
        // place moved or made narrower): the layout, whatever the words.
        assert_eq!(since(None, ground, true), Since::Ground);
        for other in [
            Ground {
                viewport: (2200, 1400),
                ..ground
            },
            Ground {
                viewport: (2600, 1588),
                ..ground
            },
            Ground {
                scale: 1.0,
                ..ground
            },
            Ground {
                places: 2,
                ..ground
            },
            Ground {
                lie: lie(424.0, 112.0, 1480.0, 2.0),
                ..ground
            },
            Ground {
                lie: lie(404.0, 112.0, 2540.0, 2.0),
                ..ground
            },
            Ground {
                lie: lie(424.0, 100.0, 2560.0, 2.0),
                ..ground
            },
            Ground {
                lie: lie(424.0, 112.0, 2560.0, 1.0),
                ..ground
            },
        ] {
            for said in [true, false] {
                assert_eq!(since(Some(ground), other, said), Since::Ground, "{other:?}");
            }
        }
        // And then nothing that was there is there: not the plates the
        // words had where they were, not one that was going.
        let (mut under, mut going) = (vec![plate(400.0, 800.0)], vec![plate(900.0, 1000.0)]);
        let wanted = vec![plate(340.0, 700.0)];
        assert!(!laid(
            &mut under,
            &mut going,
            wanted.clone(),
            Since::Ground,
            12.0
        ));
        assert_eq!((under, going), (wanted, Vec::new()));
    }

    #[test]
    fn a_title_with_snow_behind_it_is_always_drawn_over_the_drift() {
        // Wherever the snow has reached it, with plates or with none
        // (none of which there is anything yet, none there is a tile
        // for): the words are never under the snow.
        assert!(comes_forward(true, 0));
        assert!(comes_forward(true, 5));
        // And wherever a plate is drawn in its place, its own or one
        // left over from longer words, which would be over the title.
        assert!(comes_forward(false, 1));
        // With neither it is left where it was, under its window's
        // shadow.
        assert!(!comes_forward(false, 0));
    }

    #[test]
    fn every_run_of_words_has_a_plate_however_many_there_are_and_neither_place_goes_without() {
        // Thirteen runs over one window and five over the other, all with
        // snow behind them: every one is there in the frame that first
        // wants it, in both places.
        let many: Vec<Plate> = (0..13)
            .map(|at| plate(100.0 + at as f32 * 60.0, 140.0 + at as f32 * 60.0))
            .collect();
        let few: Vec<Plate> = (0..5)
            .map(|at| plate(1300.0 + at as f32 * 60.0, 1340.0 + at as f32 * 60.0))
            .collect();
        let (first, _, _) = after((Vec::new(), Vec::new()), &many, Since::Ground, 16.0);
        let (second, _, _) = after((Vec::new(), Vec::new()), &few, Since::Ground, 16.0);
        let put = in_turn(&first, &second);
        assert_eq!(put.len(), 18);
        assert_eq!(put.iter().filter(|(place, _)| *place == 1).count(), 5);
        assert!(put.iter().all(|(_, plate)| plate.strength == 1.0));
        // They are given their tiles turn and turn about: were there
        // ever fewer tiles than plates, the second place would have its
        // share of them and not what the first left.
        let places: Vec<usize> = put.iter().take(8).map(|(place, _)| *place).collect();
        assert_eq!(places, [0, 1, 0, 1, 0, 1, 0, 1]);
        assert_eq!(put[9], (1, few[4]));
        assert_eq!(put[17], (0, many[12]));
        // With many in one place only, all the same.
        assert_eq!(in_turn(&many, &[]).len(), 13);
        assert_eq!(in_turn(&[], &many).len(), 13);
        assert_eq!(in_turn(&[], &[]), []);
    }

    #[test]
    fn what_sits_on_a_windows_edge_sits_on_the_snow_there() {
        // On the edge: up by all that the snow is high.
        assert_eq!(lifted(0.0, 28.0), 28.0);
        // With no snow, or below the edge (not on this window): where it
        // is.
        assert_eq!(lifted(0.0, 0.0), 0.0);
        assert_eq!(lifted(-30.0, 28.0), 0.0);
        // Well over it, where it is; and coming down it is never moved
        // up as it goes: its foot comes down onto the snow evenly.
        assert_eq!(lifted(84.0, 28.0), 0.0);
        assert_eq!(lifted(200.0, 28.0), 0.0);
        let mut was = f32::MAX;
        for above in (0..=120).rev() {
            let above = above as f32;
            let foot = above + lifted(above, 28.0);
            assert!(foot < was && foot >= 28.0, "{above}: {foot}");
            was = foot;
        }
        assert_eq!(was, 28.0);
        // One who looks over the edge from behind it looks over the snow
        // as far as he would over the bare edge, once he is out by half
        // the snow's height.
        assert_eq!(peeking(14.0, 28.0), 28.0);
        assert_eq!(peeking(40.0, 28.0), 28.0);
        // Behind the edge, or with no snow, he is where he is; and coming
        // up he goes up all the way, without a jump.
        assert_eq!(peeking(0.0, 28.0), 0.0);
        assert_eq!(peeking(-12.0, 28.0), 0.0);
        assert_eq!(peeking(20.0, 0.0), 0.0);
        let mut was = 0.0;
        for over in 0..=40 {
            let top = over as f32 + peeking(over as f32, 28.0);
            assert!(top >= was && top - was <= 3.0, "{over}: {top}");
            was = top;
        }
    }

    #[test]
    fn how_far_along_a_sleigh_or_a_plow_is_kept_has_to_be_a_number() {
        // What `santa:at:` and `plow:at:` are given.
        assert_eq!(held_at("0.25").unwrap(), 0.25);
        assert_eq!(held_at("1").unwrap(), 1.0);
        // (Past either end is taken for that end by whoever is kept.)
        assert_eq!(held_at("-2").unwrap(), -2.0);
        for nowhere in ["nan", "NaN", "inf", "-inf", "infinity", "", "x"] {
            assert!(held_at(nowhere).is_err(), "{nowhere:?}");
        }
    }
}
