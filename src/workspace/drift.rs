//! The settled snow and the plow, as the window keeps and draws them: a
//! picture for the drift along the bottom and one for each session shown
//! at full size, and the plow's while it crosses. They are drawn over all
//! there is in the window, so that no window's shadow lies on the snow,
//! and under a panel that is open; and they keep out of the way of
//! everything in the window by themselves: no column of a drift meets
//! anything, and the plow is not drawn where it would.
//!
//! Nothing here asks for a frame but a crossing plow, and that only when
//! it has moved. The drift changes slowly: it is looked at on the frames
//! the falling snow has drawn, and of its pictures only the columns that
//! have changed are made again.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
};

use super::*;
use crate::snow::{drift, plow};

/// What a stretch of drift is drawn from: where it lies, how deep the
/// snow is there, and what there is near it in the window.
#[derive(Debug, PartialEq)]
struct Asked {
    lie: drift::Lie,
    /// How deep the snow is in the columns the plow has cleared, and in
    /// the rest; and how many columns, from the left, it has cleared.
    /// (Only along the bottom is there any difference.)
    deep: (f64, f64),
    cleared: usize,
    near: Vec<snow::Patch>,
}

impl Asked {
    /// How deep the snow is at a column.
    fn deep(&self, index: usize) -> f64 {
        if index < self.cleared {
            self.deep.0
        } else {
            self.deep.1
        }
    }
}

/// What is in a stretch's picture now: what it was last drawn from, and
/// how high each column came out. A new picture has nothing in it.
#[derive(Default)]
struct Drawn {
    asked: Option<Asked>,
    heights: Vec<u8>,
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
        let again = match &self.asked {
            Some(was)
                if (was.lie, was.deep) == (asked.lie, asked.deep) && was.near == asked.near =>
            {
                was.cleared.min(asked.cleared)..was.cleared.max(asked.cleared)
            }
            _ => 0..columns,
        };
        let mut changed: Option<(usize, usize)> = None;
        for index in again.start..again.end.min(columns) {
            let high = asked.lie.height(index, asked.deep(index), &asked.near);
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
            gpu.queue.write_texture(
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
    /// session shown at full size.
    bottom: Option<Stretch>,
    windows: Vec<Stretch>,
    plow: plow::Plow,
    plow_view: Option<PlowView>,
    /// Where the plow is this frame, if it is crossing.
    plow_look: Option<plow::Look>,
    written: Cell<Written>,
}

impl Settling {
    /// Have no pictures: there is nothing to draw.
    fn put_away(&mut self) {
        self.bottom = None;
        self.windows.clear();
        self.plow_view = None;
        self.plow_look = None;
    }

    /// Let the plow's time pass and see how much snow lies now. `band` is
    /// what the plow has to drive in, and is none while it does not snow
    /// or the window cannot be seen: then nothing is worked out and
    /// nothing kept to draw, and a plow that was crossing is over.
    ///
    /// Returns when the window is to be drawn again for any of this,
    /// which is only while the plow is crossing: when it has moved.
    fn tend(
        &mut self,
        now: Instant,
        wall: Option<f64>,
        clock: &snow::Clock,
        band: Option<plow::Band>,
    ) -> Option<Instant> {
        let next = self.plow.tend(now, wall, clock, band);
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

    /// Whether the plow is driving across now, as of the last frame.
    pub(super) fn plowing(&self) -> bool {
        self.plow_look.is_some()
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
fn stands(viewport: (u32, u32), p: &TileParams) -> Option<snow::Patch> {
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
    /// not a session is open), and never up to a window's edge.
    fn bottom_lie(&self) -> Option<drift::Lie> {
        let l = &self.layout;
        let room = self.viewport.1 as f32 - (l.centers[0].1 + l.tile.1 / 2.0);
        drift::Lie::along_the_bottom(self.viewport, room, self.scale)
    }

    /// Where the drift on a session's window lies, if the window is up
    /// and has come to rest: along its top edge, wherever that is now. A
    /// window on its way in or out has none; once it is in place it has
    /// what the others have, however lately it was opened.
    fn window_lie(&self, slot: &Slot) -> Option<drift::Lie> {
        let window = self.tile_params(slot, self.shown_pose(slot)?, true);
        let half = window.size / 2.0;
        drift::Lie::on_a_window(
            (window.center.x - half.x, window.center.y - half.y),
            window.center.x + half.x,
            window.radius,
            self.layout.label_gap,
            self.scale,
            slot.session.id,
        )
    }

    /// How many pixels high a drift on a window may be: what there is
    /// room for under the window's title.
    fn window_room(&self) -> usize {
        let (l, s) = (&self.layout, self.scale);
        let edge = (
            l.centers[0].0 - l.tile.0 / 2.0,
            l.centers[0].1 - l.tile.1 / 2.0,
        );
        let radius = pane_radius(s, 1.0);
        let lie = drift::Lie::on_a_window(edge, edge.0 + l.tile.0, radius, l.label_gap, s, 0);
        lie.map_or(0, |lie| lie.deepest)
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
        let next = self.settling.tend(now, wall, self.snow.clock(), band);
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

        // A picture for the bottom, and for each window that has a drift,
        // of the size it needs now.
        let bottom = self.bottom_lie();
        let fit = (self.settling.bottom.as_ref().zip(bottom.as_ref()))
            .is_some_and(|(stretch, lie)| stretch.fits(lie));
        if !fit {
            self.settling.bottom = bottom.map(|lie| Stretch::new(&self.scene, &self.gpu, &lie));
        }
        let lies: Vec<drift::Lie> = self
            .slots
            .iter()
            .filter_map(|slot| self.window_lie(slot))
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
    /// the plow. None of it is drawn over any of those tiles: a column of
    /// a drift stops short of whatever is over it, and the plow is left
    /// out of a frame in which something is in its way. Only the tag
    /// under a window is not in its way: it goes by in front of that.
    ///
    /// These are only pictures. Nothing that finds what is under the
    /// pointer knows of them, and they are no part of what the flakes
    /// keep clear of or are hidden by.
    pub(super) fn settled_over<'a>(
        &'a self,
        tiles: &[(&'a TileGpu, TileParams)],
    ) -> Vec<(&'a TileGpu, TileParams)> {
        let settling = &self.settling;
        if !settling.falling {
            return Vec::new();
        }
        let tag = self.tags[PROMPTS_TAG].as_ref().map(|tag| &tag.tile);
        let passed = |tile: &TileGpu| tag.is_some_and(|tag| std::ptr::eq(tile, tag));
        let there: Vec<snow::Patch> = tiles
            .iter()
            .filter_map(|(_, p)| stands(self.viewport, p))
            .collect();
        let mut over = Vec::new();
        if let Some((lie, stretch)) = self.bottom_lie().zip(settling.bottom.as_ref())
            && stretch.fits(&lie)
        {
            let cleared = lie.behind(settling.reach(self.viewport.0));
            let (behind, ahead) = (
                drift::bank(settling.lies.behind, lie.deepest),
                drift::bank(settling.lies.ahead, lie.deepest),
            );
            let asked = Asked {
                lie,
                // (Where there is only the one part, it is all there is
                // to ask about.)
                deep: match cleared {
                    0 => (ahead, ahead),
                    all if all == lie.columns => (behind, behind),
                    _ => (behind, ahead),
                },
                cleared,
                near: lie.near(&there),
            };
            over.extend(stretch.tile(&self.gpu, asked, &settling.written));
        }
        let lies = self.slots.iter().filter_map(|slot| self.window_lie(slot));
        for (lie, stretch) in lies.zip(&settling.windows) {
            if !stretch.fits(&lie) {
                continue;
            }
            let deep = drift::depth(settling.lies.all);
            let asked = Asked {
                lie,
                deep: (deep, deep),
                cleared: 0,
                near: lie.near(&there),
            };
            over.extend(stretch.tile(&self.gpu, asked, &settling.written));
        }
        // The plow drives in front of the snow it is clearing.
        if let Some((view, look)) = settling.plow_view.as_ref().zip(settling.plow_look) {
            let fixed: Vec<snow::Patch> = tiles
                .iter()
                .filter(|(tile, _)| !passed(tile))
                .filter_map(|(_, p)| stands(self.viewport, p))
                .collect();
            if !in_the_way(&look, &fixed) {
                let ((left, top), (wide, high)) = look.place();
                let size = Vec2::new(wide, high);
                let center = Vec2::new(left, top) + size / 2.0;
                over.push((&view.sprite, TileParams::plain(center.extend(0.0), size)));
            }
        }
        over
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
        let first = lie.behind(from).min(drawn.heights.len());
        let last = lie.behind(to).max(first + 1).min(drawn.heights.len());
        let Some(columns) = drawn.heights.get(first..last).filter(|c| !c.is_empty()) else {
            return 0.0;
        };
        let sum: u32 = columns.iter().map(|high| u32::from(*high)).sum();
        sum as f32 / columns.len() as f32 * lie.pixel as f32
    }

    /// Whether the plow is crossing the bottom now.
    pub(super) fn plow_driving(&self) -> bool {
        self.settling.plow_look.is_some()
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
    fn of_a_picture_only_the_columns_that_change_are_made_again() {
        let lie = drift::Lie::along_the_bottom((2600, 1600), 62.0, 2.0).unwrap();
        let asked = |deep: (f64, f64), cleared: usize, near: &[snow::Patch]| Asked {
            lie,
            deep,
            cleared,
            near: near.to_vec(),
        };
        // What is in the picture is always what was last asked for.
        let right = |drawn: &Drawn| {
            let asked = drawn.asked.as_ref().unwrap();
            drawn.heights == lie.heights(|index| asked.deep(index), &asked.near)
        };
        // A new picture has nothing in it, and while nothing lies there
        // nothing is put into it.
        let mut drawn = Drawn::default();
        assert_eq!(drawn.ask(asked((0.0, 0.0), 0, &[])), None);
        assert!(drawn.bare() && drawn.shown() == (0, 0));
        // A storm's bank: all of it, once. Asked for again, nothing.
        assert_eq!(drawn.ask(asked((0.0, 11.0), 0, &[])), Some(0..650));
        assert_eq!(drawn.ask(asked((0.0, 11.0), 0, &[])), None);
        assert!(!drawn.bare() && drawn.shown().1 == 650 && right(&drawn));
        let whole = drawn.heights.clone();
        // The plow comes: of the picture, only the columns its blade
        // has passed since the last frame and the one either side of
        // them. A frame in which it has not got to the next column makes
        // nothing again.
        assert_eq!(drawn.ask(asked((0.0, 11.0), 1, &[])), Some(0..2));
        assert_eq!(drawn.ask(asked((0.0, 11.0), 3, &[])), Some(0..4));
        assert_eq!(drawn.ask(asked((0.0, 11.0), 3, &[])), None);
        assert_eq!(drawn.ask(asked((0.0, 11.0), 4, &[])), Some(2..5));
        assert_eq!(drawn.ask(asked((0.0, 11.0), 200, &[])), Some(3..201));
        assert!(drawn.heights[..200].iter().all(|high| *high == 0));
        assert_eq!(drawn.heights[200..], whole[200..]);
        assert!(right(&drawn));
        // (Put back a little, for a picture: those columns again.)
        assert_eq!(drawn.ask(asked((0.0, 11.0), 198, &[])), Some(197..201));
        assert_eq!(drawn.heights[198..], whole[198..]);
        // The snow a hair deeper, which makes no column higher: nothing.
        assert_eq!(drawn.ask(asked((0.0, 11.001), 198, &[])), None);
        // Deeper so that some columns are a pixel higher: from the first
        // of those to the last, and none that the plow has cleared.
        let grown = drawn.ask(asked((0.0, 11.6), 198, &[])).unwrap();
        assert!(grown.start >= 197 && grown.end <= 650 && grown.len() > 50);
        assert!(right(&drawn));
        // A tag comes to be over fifty of its columns: those, which now
        // stop short of it, and the one either side.
        let tag = lie.near(&[patch((1000.0, 1552.0), (1200.0, 1580.0))]);
        assert_eq!(tag.len(), 1);
        assert_eq!(drawn.ask(asked((0.0, 11.6), 198, &tag)), Some(249..301));
        assert!(drawn.heights[250..300].iter().all(|high| *high <= 4));
        assert!(right(&drawn));
        assert_eq!(drawn.ask(asked((0.0, 11.6), 198, &tag)), None);
        // The same bank a little lower in the window (the window was
        // made taller): the picture is the same, and only goes
        // elsewhere.
        let moved = Asked {
            lie: drift::Lie {
                foot: 1700.0,
                ..lie
            },
            deep: (0.0, 11.6),
            cleared: 198,
            near: Vec::new(),
        };
        let was = drawn.ask(asked((0.0, 11.6), 198, &[]));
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
        assert_eq!(now.duration_since(began).as_secs(), 9);
        assert_eq!(settling.plow_look, None);
        // (It passes 680 of its own pixels on the way, more in a second
        // than a screen draws frames: so a frame each sixtieth of a
        // second or so, and no more.)
        assert!((520..=564).contains(&frames), "{frames}");
        // Afterwards, while what is left melts: nothing again.
        for sec in 0..900 {
            now += Duration::from_secs(1);
            let clock = at(moment + 9.0 + f64::from(sec));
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
