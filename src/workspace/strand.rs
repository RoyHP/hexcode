//! The string lights as the window keeps and draws them, and whether the
//! Dock icon wears its hat (both go by the season and the winter theme's
//! switch, and each by a switch of its own under it).
//!
//! The pictures are made once, for the size of the window's pixels: a
//! span in each of the phases its bulbs go through, and in each of those
//! with each of its bulbs out, for a flicker. A span is one tile: a frame
//! only says which picture each span shows and where. There are as many
//! tiles of each phase as the widest strand the window could have, and
//! one of each flickering picture (one bulb flickers at a time). Nothing
//! is put into a picture again while the lights twinkle.
//!
//! Where the strand hangs is worked out each frame from what that frame
//! draws, so that it is never over anything; a span near something that
//! is fading in or out (the pet's bubble) is drawn as faint as that is
//! strong, so that it fades with it, on the frames its fade draws. In the
//! app the lights never ask for a frame of their own: while they hang, it
//! snows in a window that can be seen, and the snow has it drawn ten
//! times a second (twenty in a storm), which shows any change in time.
//! Only with no flakes falling (a test's strand with the snow off, or a
//! window with no room for flakes) is a frame asked for when a bulb is to
//! change, and at no other time.

use std::cell::RefCell;

use super::*;
use crate::{
    dock,
    lights::{self, art},
};

/// The lights' pictures, and tiles enough to draw them all over the
/// width of the window: for each phase, and for each phase with each
/// bulb out.
struct View {
    pixel: u32,
    /// The pictures of the phases, for more tiles of them when the window
    /// is made wider.
    phase_pictures: Vec<wgpu::TextureView>,
    phases: Vec<Vec<TileGpu>>,
    flickers: Vec<TileGpu>,
    /// (The tiles draw these; they are kept with them.)
    _pictures: Vec<wgpu::Texture>,
}

/// What the last frame drew, for diagnostics and for a test's flicker.
#[derive(Default)]
struct Drawn {
    route: lights::Route,
    looks: Vec<u8>,
    flickering: Option<usize>,
    next: Option<u64>,
}

/// The string lights, as the window keeps them; and whether the Dock icon
/// is to wear its hat.
pub(super) struct Strand {
    /// The Dock icon is to wear its hat (it is the season for snow, with
    /// the snow on, and the hat is not turned off), as of the last frame.
    hat: bool,
    /// Whether a test has said to hang the strand, or not to, whatever
    /// the season and the switch.
    told: Option<bool>,
    clock: lights::Clock,
    /// A flicker a test asked for.
    flicker: Option<lights::Flicker>,
    view: Option<View>,
    drawn: RefCell<Drawn>,
}

impl Default for Strand {
    fn default() -> Self {
        Self {
            hat: false,
            told: None,
            clock: lights::Clock::new(Instant::now()),
            flicker: None,
            view: None,
            drawn: RefCell::default(),
        }
    }
}

/// A picture as a texture, for tiles to draw.
fn upload(gpu: &Gpu, (width, height, rgba): (u32, u32, Vec<u8>)) -> wgpu::Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("lights"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: crate::gpu::TEXTURE_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    Scene::write_pixels(gpu, &texture, &rgba);
    texture
}

/// The part of the window a tile is drawn in, which the strand keeps
/// clear of, and how much of the tile is seen. (Of one set back from the
/// screen, on its way in or out, all that it covers there.)
pub(super) fn taken(viewport: (u32, u32), p: &TileParams) -> Option<(snow::Patch, f32)> {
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
    let patch = snow::Patch {
        from: (from.x, top),
        to: (to.x, bottom),
    };
    (to.x > from.x && bottom > top).then_some((patch, p.opacity.min(1.0)))
}

impl Workspace {
    /// Whether the Dock icon is to wear its hat: Christmas is on, the snow
    /// is on and the hat is not turned off in the config
    /// file, as the last frame found; and Christmas has not ended since.
    pub fn dock_hat(&self) -> bool {
        self.strand.hat && !self.season.christmas_has_ended()
    }

    /// Note whether it is Christmas with the snow on, and have the
    /// lights' pictures and tiles while the strand is hung (none at all
    /// while it is not). Asks for no frame: the strand's own frames are
    /// asked for where it is drawn.
    pub(super) fn tend_lights(&mut self) {
        // (As this frame found it already: see `tend_season`.)
        let (season, snow) = (self.in_christmas(), self.options.config.snow);
        let config = &self.options.config;
        self.strand.hat = dock::worn(season, snow, config.dock_hat);
        if !lights::hung(season, snow && config.lights, self.strand.told) {
            self.strand.view = None;
            *self.strand.drawn.borrow_mut() = Drawn::default();
            return;
        }
        // (Nothing is made for a window that cannot be seen.)
        if !self.window_visible {
            return;
        }
        let pixel = lights::pixel(self.scale);
        let across = lights::spans_across(self.viewport.0 as f32, self.scale);
        let (scene, gpu) = (&self.scene, &self.gpu);
        // A wider window needs more tiles of each phase, not new pictures.
        if let Some(view) = self.strand.view.as_mut().filter(|view| view.pixel == pixel) {
            for (tiles, picture) in view.phases.iter_mut().zip(&view.phase_pictures) {
                while tiles.len() < across {
                    tiles.push(scene.create_tile(gpu, picture));
                }
            }
            return;
        }
        let mut pictures = Vec::new();
        let mut views = Vec::new();
        let mut tiles = |levels: [u8; art::COLOURS], count: usize| {
            let texture = upload(gpu, art::span(pixel, levels));
            let view = texture.create_view(&Default::default());
            let tiles = (0..count)
                .map(|_| scene.create_tile(gpu, &view))
                .collect::<Vec<_>>();
            pictures.push(texture);
            views.push(view);
            tiles
        };
        let phases: Vec<Vec<TileGpu>> = (0..lights::PHASES)
            .map(|phase| tiles(lights::levels(phase), across))
            .collect();
        let flickers = (0..lights::PHASES * art::COLOURS)
            .flat_map(|at| {
                let mut levels = lights::levels(at / art::COLOURS);
                levels[at % art::COLOURS] = 0;
                tiles(levels, 1)
            })
            .collect();
        // (The first are the phases'.)
        views.truncate(lights::PHASES);
        self.strand.view = Some(View {
            pixel,
            phase_pictures: views,
            phases,
            flickers,
            _pictures: pictures,
        });
    }

    /// The strand, to draw behind the tiles there are: each span that is
    /// clear of all of them (fading with one that fades near it), and
    /// each of its bulbs as bright as it is now. Asks for a frame when a
    /// bulb is next to change, unless the snow is falling, which in the
    /// app it always is while the strand hangs, save in Low Power Mode. Nothing in a window that
    /// cannot be seen, and nothing with no title bar to hang in.
    ///
    /// These are only pictures: nothing that finds what is under the
    /// pointer knows of them.
    pub(super) fn strung_lights<'a>(
        &'a self,
        now: Instant,
        tiles: &[(&'a TileGpu, TileParams)],
        sooner: &mut impl FnMut(Instant),
    ) -> Vec<(&'a TileGpu, TileParams)> {
        let strand = &self.strand;
        let mut drawn = strand.drawn.borrow_mut();
        let Some(view) = strand.view.as_ref().filter(|_| self.window_visible) else {
            *drawn = Drawn::default();
            return Vec::new();
        };
        let mut there: Vec<(snow::Patch, f32)> = tiles
            .iter()
            .filter_map(|(_, p)| taken(self.viewport, p))
            .collect();
        // The window's own buttons, which the system draws.
        if self.top_inset > 0.0 {
            let buttons = snow::Patch {
                from: (0.0, 0.0),
                to: (WINDOW_BUTTONS.x * self.scale, WINDOW_BUTTONS.y * self.scale),
            };
            there.push((buttons, 1.0));
        }
        let width = self.viewport.0 as f32;
        let route = lights::route(width, self.scale, self.top_inset, &there);
        let bulbs = route.indices();
        let seed = self.snow.clock().seed();
        let at = strand.clock.at(now);
        let looks = lights::looks(seed, at, &bulbs, strand.flicker);
        // (While the snow falls it has the window drawn often enough.)
        let next = if self.snow.clock().moves() {
            None
        } else {
            lights::next_change(seed, at, &bulbs, strand.flicker)
        };
        if let Some(next) = next {
            sooner(strand.clock.when(next));
        }
        // Each span in its phase, or with a bulb out if it is the one
        // flickering.
        let flicker = lights::flicker_at(seed, at, &bulbs, strand.flicker);
        let size = Vec2::new((art::SPAN + 1) as f32, art::HEIGHT as f32) * view.pixel as f32;
        let mut used = [0; lights::PHASES];
        let mut out = Vec::new();
        for (span, seen) in route.spans().zip(&route.seen) {
            let phase = lights::phase(seed, span, at);
            let tile = match flicker {
                Some(flicker) if flicker.bulb / art::COLOURS == span && flicker.out(at) => view
                    .flickers
                    .get(phase * art::COLOURS + flicker.bulb % art::COLOURS),
                _ => {
                    used[phase] += 1;
                    view.phases[phase].get(used[phase] - 1)
                }
            };
            let Some(tile) = tile else {
                continue;
            };
            let from = route.covers(span).from;
            let center = Vec2::new(from.0, from.1) + size / 2.0;
            out.push((
                tile,
                TileParams {
                    opacity: *seen,
                    ..TileParams::plain(center.extend(0.0), size)
                },
            ));
        }
        *drawn = Drawn {
            flickering: lights::flickering(seed, at, &bulbs, strand.flicker),
            route,
            looks,
            next: next.map(|next| next - at),
        };
        out
    }

    /// For tests: `on` hangs the strand whatever the season and the snow
    /// switch (in a development build), `off` takes it down, and `auto`
    /// leaves it to them again; `at:SECONDS` puts the lights' clock at
    /// that moment; `flicker` has the middle bulb of the last frame's
    /// strand flicker now, and `flicker:N` the Nth from the left (from 0).
    pub fn lights_command(&mut self, command: &str) -> Result<()> {
        let usage = || anyhow::anyhow!("lights:on|off|auto|at:SECONDS|flicker[:N]");
        let now = Instant::now();
        let (order, rest) = command.split_once(':').unwrap_or((command, ""));
        match (order, rest) {
            ("on", "") => {
                if !cfg!(debug_assertions) {
                    anyhow::bail!("lights:on: only a development build hangs them out of season");
                }
                self.strand.told = Some(true);
            }
            ("off", "") => self.strand.told = Some(false),
            ("auto", "") => self.strand.told = None,
            ("at", secs) => {
                let secs: f64 = secs.parse().map_err(|_| usage())?;
                if !(0.0..=1e9).contains(&secs) {
                    anyhow::bail!("lights:at: SECONDS is a moment, from 0 to 1000000000");
                }
                self.strand.clock.put(now, (secs * 1000.0) as u64);
            }
            ("flicker", which) => {
                let drawn = self.strand.drawn.borrow();
                let bulbs = drawn.route.indices();
                if bulbs.is_empty() {
                    anyhow::bail!(
                        "lights:flicker: the last frame drew no strand ({})",
                        self.lights_line()
                    );
                }
                let which = match which {
                    "" => bulbs.len() / 2,
                    which => which.parse().map_err(|_| usage())?,
                };
                let bulb = *bulbs.get(which).ok_or_else(|| {
                    anyhow::anyhow!("lights:flicker: there are bulbs 0 to {}", bulbs.len() - 1)
                })?;
                drop(drawn);
                let from = self.strand.clock.at(now);
                self.strand.flicker = Some(lights::Flicker { bulb, from });
            }
            _ => return Err(usage()),
        }
        Ok(())
    }

    /// Whether the Dock icon wears its hat, as the last frame found, in a
    /// line for diagnostics: or why it does not.
    pub(super) fn dock_hat_line(&self) -> String {
        let config = &self.options.config;
        let why = match (self.in_christmas(), config.snow, config.dock_hat) {
            _ if self.dock_hat() => return "dock hat: worn".to_owned(),
            (false, _, _) => "it is not the season",
            (_, false, _) => "Snow is off",
            (_, _, false) => "the hat is off in the settings",
            _ => "no frame has been drawn yet",
        };
        format!("dock hat: none: {why}")
    }

    /// The strand in a line, for diagnostics: as the last frame drew it,
    /// or why there is none.
    pub(super) fn lights_line(&self) -> String {
        let config = &self.options.config;
        let (season, snow) = (self.in_christmas(), config.snow);
        if !lights::hung(season, snow && config.lights, self.strand.told) {
            let why = match self.strand.told {
                Some(false) => "a test took them down",
                _ if !season => "it is not the season",
                _ if !snow => "Snow is off",
                _ => "the lights are off in the settings",
            };
            return format!("lights: none: {why}");
        }
        if !self.window_visible {
            return "lights: none: the window cannot be seen".to_owned();
        }
        let drawn = self.strand.drawn.borrow();
        lights::describe(
            &drawn.route,
            &drawn.looks,
            drawn.flickering,
            drawn.next,
            self.scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_tile_takes_is_where_it_is_drawn_and_as_much_as_it_is_seen() {
        let tag = TileParams::plain(Vec3::new(498.0, 66.0, 0.0), Vec2::new(176.0, 28.0));
        let (at, seen) = taken((2600, 1600), &tag).unwrap();
        assert_eq!((at.from, at.to, seen), ((410.0, 52.0), (586.0, 80.0), 1.0));
        let fading = TileParams {
            opacity: 0.25,
            ..tag
        };
        assert_eq!(taken((2600, 1600), &fading).unwrap().1, 0.25);
        let gone = TileParams {
            opacity: 0.0,
            ..tag
        };
        assert!(taken((2600, 1600), &gone).is_none());
        let cut = TileParams {
            clip: Some((60.0, 70.0)),
            ..tag
        };
        let (at, _) = taken((2600, 1600), &cut).unwrap();
        assert_eq!((at.from.1, at.to.1), (60.0, 70.0));
    }

    #[test]
    fn out_of_season_or_with_the_snow_off_the_hat_is_off_and_no_strand_hangs() {
        for (season, snow) in [(false, true), (true, false), (false, false)] {
            assert!(!dock::worn(season, snow, true));
            assert!(!lights::hung(season, snow, None));
        }
        assert!(dock::worn(true, true, true) && lights::hung(true, true, None));
    }
}
