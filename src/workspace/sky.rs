//! What is in the air over the window in winter: the falling snow, which
//! is behind everything, and the sleigh, which is in front of it.
//!
//! The snow keeps clear of whatever is to be read, and is not drawn where
//! a window hides it (`snow_behind`). Whether anything of the winter can
//! be there at all is asked here too, by the others as well
//! (`santa_grounded`: the season, the setting, the room, and whether the
//! window can be seen). What has settled is in `drift`, and what the
//! sleigh lets go in `presents`.

use super::*;

/// Tiles lower than this, in points, are labels and buttons, which snow
/// keeps clear of.
const SNOWLESS_HEIGHT: f32 = 40.0;

/// The part of the window a label or a button is drawn in, which the snow
/// keeps clear of: such a tile is lower than `low`. Of one that is cut off
/// at the edge of a scrolled stack, only the part that is drawn counts:
/// there is nothing to keep clear of where it is not. It is taken out to
/// whole pixels, so that a flake is cut at whole pixels and no pixel the
/// label is on at all has any of a flake.
fn snow_kept_clear(p: &TileParams, low: f32) -> Option<snow::Patch> {
    if p.size.y >= low {
        return None;
    }
    let half = p.size / 2.0;
    let (from, to) = p.clip.unwrap_or((f32::MIN, f32::MAX));
    let (top, bottom) = (
        (p.center.y - half.y).max(from),
        (p.center.y + half.y).min(to),
    );
    (bottom > top).then(|| {
        snow::Patch {
            from: (p.center.x - half.x, top),
            to: (p.center.x + half.x, bottom),
        }
        .whole()
    })
}

/// The part of the window a session's window hides the snow in, as it is
/// drawn this frame (on its way in or out it is smaller, and elsewhere):
/// all of it but its round corners, while nothing can be seen through it.
/// (Its terminal's picture has a background all over.)
fn snow_covered(viewport: (u32, u32), p: &TileParams) -> Option<snow::Patch> {
    if p.opacity < 1.0 || p.clip.is_some() {
        return None;
    }
    let [corner, _, opposite, _] = Scene::corners(viewport, p);
    let inset = Vec2::splat(p.radius + 1.0);
    let (from, to) = (corner.min(opposite) + inset, corner.max(opposite) - inset);
    (to.cmpgt(from).all()).then_some(snow::Patch {
        from: from.into(),
        to: to.into(),
    })
}

/// Why the sleigh cannot fly now, if it cannot: the first of these that
/// is so. It flies in the season for snow, with the snow turned on (the
/// same as the flakes), in a window with room for it that can be seen.
pub(super) fn sleigh_grounded(
    season: bool,
    snow: bool,
    room: bool,
    seen: bool,
) -> Option<santa::Grounded> {
    if !season {
        Some(santa::Grounded::Season)
    } else if !snow {
        Some(santa::Grounded::Off)
    } else if !room {
        Some(santa::Grounded::Small)
    } else if !seen {
        Some(santa::Grounded::Unseen)
    } else {
        None
    }
}

/// Give the frame being drawn what the sleigh asks of it: another frame
/// at once while it flies, and otherwise one no later than the moment it
/// may next set out.
pub(super) fn heed_sleigh(
    next: santa::Next,
    animating: &mut bool,
    sooner: &mut impl FnMut(Instant),
) {
    let (flying, wake) = next.asks();
    *animating |= flying;
    if let Some(at) = wake {
        sooner(at);
    }
}

/// The sleigh's picture: a tile, and which frame is in its texture now.
pub(super) struct SantaView {
    sprite: TileGpu,
    pixels: wgpu::Texture,
    drawn: Option<usize>,
}

/// Flakes as tiles, each with a picture of its kind, and the labels they
/// are cut at (see `snow::Snow::drawn`).
pub(super) fn flake_tiles<'a>(
    flakes: impl Iterator<Item = (snow::Flake, usize)>,
    pictures: &'a [TileGpu],
    front: &snow::Front,
) -> (Vec<(&'a TileGpu, TileParams)>, Vec<[f32; 4]>) {
    let flakes: Vec<_> = flakes
        .filter_map(|(flake, cuts)| {
            let tile = pictures.get(flake.kind)?;
            let size = Vec2::splat(flake.size);
            let center = Vec2::new(flake.x, flake.y) + size / 2.0;
            let params = TileParams {
                opacity: flake.opacity,
                cuts,
                ..TileParams::plain(center.extend(0.0), size)
            };
            Some((tile, params))
        })
        .collect();
    // The labels as far as any flake is cut at them.
    let most = flakes.iter().map(|(_, p)| p.cuts).max().unwrap_or(0);
    let cuts = front.clear[..most]
        .iter()
        .map(|patch| [patch.from.0, patch.from.1, patch.to.0, patch.to.1])
        .collect();
    (flakes, cuts)
}

impl Workspace {
    /// Where it snows: mostly in what the sessions do not cover.
    pub(super) fn sky(&self) -> snow::Sky {
        let l = &self.layout;
        snow::Sky {
            width: self.viewport.0 as f32,
            height: self.viewport.1 as f32,
            strip: self.active.map(|_| l.centers[0].0 - l.tile.0 / 2.0),
            scale: self.scale,
        }
    }

    /// Whether it snows: it is the season, and the setting is on.
    pub(super) fn snowing(&self) -> bool {
        self.options.config.snow && self.in_winter()
    }

    /// Let the snow fall, and have tiles enough for the flakes in sight;
    /// returns when they next move, if they are falling.
    pub(super) fn let_it_snow(&mut self, now: Instant) -> Option<Instant> {
        let sky = self.snowing().then(|| self.sky());
        // A window that cannot be seen is left alone: the flakes hang
        // where they are, and the weather with them. On a Mac that is to
        // save power they hang as well, but in sight.
        let air = match (self.window_visible, self.low_power) {
            (false, _) => snow::Air::Unseen,
            (true, true) => snow::Air::Still,
            (true, false) => snow::Air::Falls,
        };
        let next = self.snow.tend(now, sky, air);
        if sky.is_none() {
            self.snow_tiles.clear();
        } else if self.snow_tiles.is_empty() {
            let (scene, gpu) = (&self.scene, &self.gpu);
            self.snow_tiles = (0..snow::KINDS)
                .map(|kind| snow::picture(kind, self.scale))
                .map(|(size, rgba)| scene.create_picture(gpu, size, &rgba))
                .collect();
        }
        next
    }

    /// For tests: `seed:N` has the weather of that seed from its start,
    /// `at:SECONDS` puts it where it has snowed that far (in seconds of an
    /// ordinary fall), and `light`, `usual`, `heavy`, `building`, `storm`
    /// and `easing` put it at the next moment the weather is that.
    pub fn snow_command(&mut self, command: &str) -> Result<()> {
        let clock = self.snow.clock();
        let (seed, at) = match command.split_once(':') {
            Some(("seed", seed)) => (seed.parse()?, 0.0),
            Some(("at", at)) => (clock.seed(), at.parse()?),
            _ => {
                let look = snow::Look::named(command).ok_or_else(|| {
                    anyhow::anyhow!(
                        "snow:seed:N|at:SECONDS|light|usual|heavy|building|storm|easing"
                    )
                })?;
                let at = snow::when(clock.seed(), clock.fallen(), look)
                    .ok_or_else(|| anyhow::anyhow!("this seed has no such weather to come"))?;
                (clock.seed(), at)
            }
        };
        self.snow.put(snow::Clock::at(seed, at));
        Ok(())
    }

    /// Why the sleigh cannot fly now, if it cannot.
    pub(super) fn santa_grounded(&self) -> Option<santa::Grounded> {
        // (One that is in the air as Christmas ends flies on.)
        sleigh_grounded(
            self.in_christmas() || self.in_winter() && self.santa.flying(),
            self.options.config.snow,
            santa::pixel(self.viewport, self.scale).is_some(),
            self.window_visible,
        )
    }

    /// Let the sleigh's time pass, and have its picture ready while it is
    /// in the air; returns what it needs next: a frame at once while it
    /// flies, otherwise one at the moment it may next set out, and nothing
    /// at all while the window cannot be seen or it does not snow. A
    /// flight that falls due sets out when it is its turn (see `turns`).
    pub(super) fn tend_santa(&mut self, now: Instant) -> santa::Next {
        let grounded = self.santa_grounded();
        // (The clock as this frame read it: see `tend_eve`.)
        let wall = self.eve.wall().filter(|_| grounded.is_none());
        let turns = &mut self.turns.turns;
        let next = self.santa.tend_in_turn(now, wall, grounded, turns);
        let Some(look) = self.santa.look(now, self.viewport, self.scale) else {
            // Between flights there is nothing of it.
            self.santa_view = None;
            return next;
        };
        let view = self.santa_view.get_or_insert_with(|| {
            let (sprite, pixels) =
                self.scene
                    .create_pixels(&self.gpu, santa::WIDTH as u32, santa::HEIGHT as u32);
            SantaView {
                sprite,
                pixels,
                drawn: None,
            }
        });
        if view.drawn != Some(look.frame) {
            Scene::write_pixels(&self.gpu, &view.pixels, &santa::picture(look.frame));
            view.drawn = Some(look.frame);
        }
        next
    }

    /// The sleigh where it is now, each of its pixels a whole number of
    /// the screen's. (What finds what is under the pointer knows nothing of
    /// it: a press on it is looked for before all else, see
    /// `press_on_santa`.)
    pub(super) fn santa_tile(&self, now: Instant) -> Option<(&TileGpu, TileParams)> {
        let view = self.santa_view.as_ref()?;
        let look = self.santa.look(now, self.viewport, self.scale)?;
        let size = Vec2::new(santa::WIDTH as f32, santa::HEIGHT as f32) * look.pixel as f32;
        let center = Vec2::new(look.x, look.y) + size / 2.0;
        Some((&view.sprite, TileParams::plain(center.extend(0.0), size)))
    }

    /// For tests: `fly` sets it out now and `at:FRACTION` keeps it that
    /// far along its way for a picture, either on the way of seed 1 or,
    /// with `:SEED` after it, of another; `off` puts it away; and
    /// `clock:SEED` has it fly by the clock from now on, as in the app,
    /// at the moments that seed gives. Where it cannot fly (it is not the
    /// season, the snow is off, the window is too small or cannot be
    /// seen), `fly` and `at` say so: a test that asks for a sleigh and
    /// gets none must not pass for it.
    pub fn santa_command(&mut self, command: &str) -> Result<()> {
        let usage = || anyhow::anyhow!("santa:fly[:SEED]|at:FRACTION[:SEED]|off|clock:SEED");
        let mut parts = command.split(':');
        let held = match parts.next() {
            Some("fly") => None,
            Some("at") => Some(drift::held_at(parts.next().ok_or_else(usage)?)?),
            Some("off") => {
                self.santa.land();
                return Ok(());
            }
            Some("clock") => {
                self.santa
                    .by_clock(parts.next().ok_or_else(usage)?.parse()?);
                return Ok(());
            }
            _ => return Err(usage()),
        };
        let seed = parts.next().map(str::parse).transpose()?.unwrap_or(1);
        if let Some(grounded) = self.santa_grounded() {
            anyhow::bail!(
                "santa:{command}: the sleigh cannot fly: {} (it flies from November to 6 January, HEXCODE_DAY in a development build, with Snow on, in a window large enough that can be seen)",
                grounded.why()
            );
        }
        self.santa.fly(Instant::now(), seed, held);
        Ok(())
    }

    /// The flakes to draw behind the tiles there are, and the labels they
    /// are cut at. Labels and buttons can be seen through, so a flake
    /// passes behind one with none of it drawn there: nothing to be read
    /// has specks in it, and no flake comes or goes all at once at the
    /// edge of one. A flake wholly behind a label or a session's window
    /// is left out: none of it would be seen, and every flake drawn
    /// costs, in a storm most of all.
    pub(super) fn snow_behind<'a>(
        &'a self,
        tiles: &[(&'a TileGpu, TileParams)],
    ) -> (Vec<(&'a TileGpu, TileParams)>, Vec<[f32; 4]>) {
        // (Nothing to work out while no flake is in sight.)
        if !self.snow.in_sight() {
            return Default::default();
        }
        let front = self.in_front_of_the_snow(tiles);
        let flakes = self.snow.drawn(&front, crate::gpu::scene::CUTS);
        flake_tiles(flakes, &self.snow_tiles, &front)
    }

    /// What the snow is behind, as this frame draws it, and whatever else
    /// falls where it would (see `valentine`).
    pub(super) fn in_front_of_the_snow(&self, tiles: &[(&TileGpu, TileParams)]) -> snow::Front {
        // A large font makes labels taller.
        let l = &self.layout;
        let low = [l.heading_h, l.label_h, l.stack_label_h, l.button_h]
            .into_iter()
            .fold(SNOWLESS_HEIGHT * self.scale, |low, h| low.max(h * 1.2));
        let window = |tile: &TileGpu| {
            self.slots
                .iter()
                .any(|slot| std::ptr::eq(tile, &slot.pane_tile))
        };
        snow::Front {
            clear: tiles
                .iter()
                .filter_map(|(_, p)| snow_kept_clear(p, low))
                .collect(),
            covered: tiles
                .iter()
                .filter(|(tile, _)| window(tile))
                .filter_map(|(_, p)| snow_covered(self.viewport, p))
                .collect(),
        }
        .joined(self.scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(center: (f32, f32), size: (f32, f32)) -> TileParams {
        TileParams::plain(
            Vec3::new(center.0, center.1, 0.0),
            Vec2::new(size.0, size.1),
        )
    }

    #[test]
    fn the_snow_keeps_clear_of_labels_and_buttons_where_they_are_drawn() {
        // A label is lower than a window: all of it is kept clear.
        let label = tile((300.0, 100.0), (200.0, 40.0));
        let patch = snow_kept_clear(&label, 80.0).unwrap();
        assert_eq!((patch.from, patch.to), ((200.0, 80.0), (400.0, 120.0)));
        // One between pixels is taken out to the whole pixels it is on.
        let between = tile((300.5, 100.25), (200.0, 40.0));
        let patch = snow_kept_clear(&between, 80.0).unwrap();
        assert_eq!((patch.from, patch.to), ((200.0, 80.0), (401.0, 121.0)));
        // A window, or a preview of one, is not a label.
        assert_eq!(
            snow_kept_clear(&tile((300.0, 300.0), (200.0, 80.0)), 80.0),
            None
        );
        assert_eq!(
            snow_kept_clear(&tile((300.0, 300.0), (200.0, 400.0)), 80.0),
            None
        );
        // Of a label cut off at the edge of a scrolled stack, only the
        // part that is drawn; of one cut off altogether, nothing.
        let cut = TileParams {
            clip: Some((90.0, 500.0)),
            ..label
        };
        let patch = snow_kept_clear(&cut, 80.0).unwrap();
        assert_eq!((patch.from, patch.to), ((200.0, 90.0), (400.0, 120.0)));
        let gone = TileParams {
            clip: Some((120.0, 500.0)),
            ..label
        };
        assert_eq!(snow_kept_clear(&gone, 80.0), None);
    }

    #[test]
    fn a_window_hides_the_snow_behind_all_of_it_but_its_corners_while_it_is_solid() {
        let viewport = (2600, 1600);
        let window = TileParams {
            radius: 15.0,
            ..tile((1400.0, 800.0), (2000.0, 1400.0))
        };
        // At rest it covers where it is, less its round corners.
        let patch = snow_covered(viewport, &window).unwrap();
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(patch.from, (416.0, 116.0)), "{patch:?}");
        assert!(near(patch.to, (2384.0, 1484.0)), "{patch:?}");
        // A flake just inside its edge is behind it; one across the
        // edge, or in a corner's cut, is not.
        let flake = |x: f32, y: f32| snow::Flake {
            x,
            y,
            size: 12.0,
            opacity: 0.3,
            kind: 2,
        };
        let front = snow::Front {
            covered: vec![patch],
            ..Default::default()
        };
        let drawn = |x: f32, y: f32| flake(x, y).drawn(&front, 64).is_some();
        assert!(!drawn(420.0, 600.0));
        assert!(drawn(412.0, 600.0));
        assert!(drawn(404.0, 104.0));
        assert!(drawn(2380.0, 600.0));
        // While it can be seen through (coming or going), or is cut off,
        // it hides nothing.
        let faint = TileParams {
            opacity: 0.99,
            ..window
        };
        assert_eq!(snow_covered(viewport, &faint), None);
        let cut = TileParams {
            clip: Some((0.0, 800.0)),
            ..window
        };
        assert_eq!(snow_covered(viewport, &cut), None);
        // Further off (on its way in or out) it is smaller on the
        // window, and covers only that: within where it would be at
        // rest, and about its own middle.
        let far = TileParams {
            center: Vec3::new(1400.0, 800.0, -800.0),
            ..window
        };
        let small = snow_covered(viewport, &far).unwrap();
        assert!(small.from.0 > patch.from.0 + 50.0 && small.from.1 > patch.from.1 + 50.0);
        assert!(small.to.0 < patch.to.0 - 50.0 && small.to.1 < patch.to.1 - 50.0);
        // (This window is 100 pixels right of the middle of the picture.)
        let middle = (
            (small.from.0 + small.to.0) / 2.0,
            (small.from.1 + small.to.1) / 2.0,
        );
        assert!(middle.0 > 1300.0 && middle.0 < 1400.0 && (middle.1 - 800.0).abs() < 0.5);
        // One all corners covers nothing.
        let dot = TileParams {
            radius: 15.0,
            ..tile((100.0, 100.0), (30.0, 30.0))
        };
        assert_eq!(snow_covered(viewport, &dot), None);
    }

    #[test]
    fn a_flight_has_the_window_drawn_again_at_once_and_a_landed_one_does_not() {
        let now = Instant::now();
        let heed = |next: santa::Next, mut animating: bool| {
            let mut wakes = Vec::new();
            heed_sleigh(next, &mut animating, &mut |at| wakes.push(at));
            (animating, wakes)
        };
        // A sleigh set out by a test, as the window keeps it: while it is
        // in the air every frame asks for the next at once.
        let mut sleigh = Options::default().offscreen().sleigh();
        sleigh.fly(now, 1, None);
        let frame = Duration::from_millis(16);
        for frames in 0..490 {
            let next = sleigh.tend(now + frame * frames, None, None);
            assert_eq!(heed(next, false), (true, vec![]), "frame {frames}");
        }
        // Once it is across, no more are asked for; nor after it is put
        // away, nor while it is kept still for a picture.
        let next = sleigh.tend(now + santa::CROSSING, None, None);
        assert_eq!(heed(next, false), (false, vec![]));
        sleigh.fly(now, 1, None);
        sleigh.land();
        assert_eq!(heed(sleigh.tend(now, None, None), false), (false, vec![]));
        sleigh.fly(now, 1, Some(0.5));
        assert_eq!(heed(sleigh.tend(now, None, None), false), (false, vec![]));
        // Something else that moves is not stopped by a sleigh that does
        // not, and a wait for the sleigh's moment is a wake-up then.
        assert_eq!(heed(santa::Next::Nothing, true), (true, vec![]));
        let wake = now + Duration::from_secs(600);
        assert_eq!(heed(santa::Next::At(wake), false), (false, vec![wake]));
        assert_eq!(heed(santa::Next::At(wake), true), (true, vec![wake]));
    }

    #[test]
    fn the_sleigh_is_kept_down_by_the_first_thing_that_keeps_it_down() {
        use santa::Grounded;
        // In season, with the snow on, in a window with room that can be
        // seen: nothing does.
        assert_eq!(sleigh_grounded(true, true, true, true), None);
        for (season, snow, room, seen, why) in [
            (false, true, true, true, Grounded::Season),
            (true, false, true, true, Grounded::Off),
            (true, true, false, true, Grounded::Small),
            (true, true, true, false, Grounded::Unseen),
            // More than one thing: the season before the setting, either
            // before the window.
            (false, false, false, false, Grounded::Season),
            (true, false, false, false, Grounded::Off),
            (true, true, false, false, Grounded::Small),
        ] {
            assert_eq!(sleigh_grounded(season, snow, room, seen), Some(why));
        }
    }
}
