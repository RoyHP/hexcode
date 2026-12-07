//! The snowman (see `snow::snowman`), as the window keeps and draws it:
//! its storm's plan and what it saw of a late plow, one picture, and
//! where the last frame had it stand. It stands in the bottom right
//! corner, on the bottom edge, in front of the bank along it and of the
//! corner of the session's window there: a little of the bank's snow, as
//! the last frame drew that, is drawn again over its foot (as for those
//! who cross the bottom, see `runners`), a pixel of it in an ordinary fall where so much lies
//! there (where the layer is thinner, or the plow has been, it stands on
//! the bare edge) and more in a storm's bank, so that it stands in the
//! snow and is never under it. It is
//! drawn with the settled snow, straight after the bank: so the plow,
//! whoever crosses the bottom and whatever the bank passes behind are in
//! front of it, and a panel that is open is over it.
//!
//! It is in front of the corner of the session's window, and of nothing
//! else: a frame in which anything else of the window is in its place (a
//! preview dragged across it, the tag under a window too narrow to hold
//! both) is drawn without it. A present keeps clear of its corner (see
//! `Workspace::present_survey`). It is in no hit test.
//!
//! Nothing here asks for a frame. It is looked at on the frames the
//! falling snow draws, its storm's plan is worked out once a storm, and
//! the pictures are made again only when they are to look otherwise. The
//! plow is looked at too, at the moment the snowman would melt: one that
//! is late is waited for (see `snow::snowman`).

use std::cell::Cell;

use super::*;
use crate::snow::snowman::{self, Coming, Corner, Look, NoRoom, Phase, Place, WADES};

/// What a `snowman:` step of a test asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    /// Have it look so, whatever the weather: nothing at all, or so far
    /// built or melted.
    Stand(Option<Look>),
    /// Have it be what the weather has made of it again.
    Weather,
    /// Put the snow at the next moment it is in a phase of its time.
    Next(Phase),
}

/// Read a `snowman:` step. Anything after what it takes is a mistake, and
/// said to be.
fn order(command: &str) -> Result<Order> {
    let usage = || {
        anyhow::anyhow!(
            "snowman:none|mound|ball|two|head[:hat]|coal[:hat]|carrot[:hat]|arms[:hat]|scarf[:hat]|finished|slumped[:hat]|tilted[:hat]|heap[:hat]|auto|next:waiting|building|finished|thawing|gone"
        )
    };
    let mut parts = command.split(':');
    let name = parts.next().unwrap_or_default();
    let order = match name {
        "auto" => Order::Weather,
        "next" => Order::Next(parts.next().and_then(Phase::named).ok_or_else(usage)?),
        "none" => Order::Stand(None),
        name => {
            let hat = match parts.clone().next() {
                Some("hat") => {
                    parts.next();
                    true
                }
                _ => false,
            };
            let look = Look::named(name, hat).ok_or_else(usage)?;
            // (A hat asked for one with no head to wear it is a mistake.)
            if hat && !look.wears.hat {
                return Err(usage());
            }
            Order::Stand(Some(look))
        }
    };
    match parts.next() {
        Some(_) => Err(usage()),
        None => Ok(order),
    }
}

/// Its picture: a tile, its texture, and what is in the texture now.
struct View {
    sprite: TileGpu,
    pixels: wgpu::Texture,
    drawn: Option<Look>,
}

/// The snow before its foot, where it stands in a bank: a picture as wide
/// as it is, and what is in it now.
struct Wade {
    sprite: TileGpu,
    pixels: wgpu::Texture,
    drawn: Option<drift::Lip>,
}

/// How a frame has it: how it looks, where, and how many of its pixels
/// deep in the snow it stands at the most (none where none lies).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    look: Look,
    place: Place,
    wades: usize,
}

/// The snowman as the window keeps it.
#[derive(Default)]
pub(super) struct Standing {
    snowman: snowman::Snowman,
    /// What a test's step has it look like, if one has.
    forced: Option<Option<Look>>,
    view: Option<View>,
    wade: Option<Wade>,
    /// How the last frame had it: none where there is nothing of it or
    /// no room for it, and while it does not snow.
    shown: Option<Shown>,
    /// Whether the last frame left it out for something that was in its
    /// place.
    taken: Cell<bool>,
    /// How many times its picture has been made.
    made: u32,
}

/// Why it has no place, in words.
fn why_no_room(none: NoRoom) -> String {
    match none {
        NoRoom::Low { room, needs } => {
            format!("the strip under the windows is {room:.1} points high and it needs {needs:.1}")
        }
        NoRoom::Narrow => "the window is too narrow for it".to_owned(),
    }
}

/// The corner as the snowman finds it in a window laid out so, with
/// cells of labels `cell` wide: where the right-hand one of the sessions'
/// windows ends, and what it keeps clear of: the stack's column, and the
/// tag under the right-hand window (which begins where the window does,
/// twelve cells and one more for what is around them).
fn corner(layout: &Layout, viewport: (u32, u32), scale: f32, cell: f32) -> Corner {
    let l = layout;
    let window = l.centers[1].0 - l.tile.0 / 2.0;
    Corner {
        viewport,
        scale,
        right: l.centers[1].0 + l.tile.0 / 2.0,
        clear: (l.preview_left + l.preview_w)
            .max(l.stack_w)
            .max(window + 6.0 * scale + 13.0 * cell),
    }
}

/// Whether two parts of the window have anything in common.
fn meets(patch: &snow::Patch, (from, to): ((f32, f32), (f32, f32))) -> bool {
    patch.from.0 < to.0 && patch.to.0 > from.0 && patch.from.1 < to.1 && patch.to.1 > from.1
}

impl Workspace {
    /// Why there is no snowman now, if there is none: as for all that
    /// comes of the snow.
    fn snowman_grounded(&self) -> Option<santa::Grounded> {
        sleigh_grounded(
            snow::in_season(),
            self.options.config.snow,
            true,
            self.window_visible,
        )
    }

    /// The corner as the snowman finds it now.
    fn snowman_corner(&self) -> Corner {
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        corner(&self.layout, self.viewport, self.scale, cell)
    }

    /// The part of the window a present is to keep clear of for the
    /// snowman: all of its corner, whatever there is of it yet, while it
    /// is the season and the snow is on.
    pub(super) fn snowman_block(&self) -> Option<santa::present::Block> {
        if !self.snowing() {
            return None;
        }
        let place = self.snowman_corner().place().ok()?;
        let (from, to) = place.bounds();
        Some(santa::present::Block { from, to })
    }

    /// See what the snow has made of the snowman by now, and whether a
    /// plow it is to wait for is on its way (the plow is tended first),
    /// where it stands on the bank as the last frame drew that, and have
    /// its pictures ready if they are to look otherwise. While it does
    /// not snow (it is not the season, the snow is off, the window cannot
    /// be seen) there is nothing of it and nothing is worked out. This
    /// asks for no frame: it is done on the frames there are.
    pub(super) fn tend_snowman(&mut self) {
        let clock = self.snow.clock();
        if !snow::drift::falling(clock) {
            (self.snowman.view, self.snowman.wade) = (None, None);
            self.snowman.shown = None;
            return;
        }
        let plow = self.settling.plow();
        let coming = if plow.driving() {
            Coming::Crossing
        } else if plow.waits() {
            Coming::Waits
        } else {
            Coming::Not
        };
        let life = self.snowman.snowman.at(clock, coming);
        let look = self.snowman.forced.unwrap_or_else(|| life.look());
        let place = self.snowman_corner().place().ok();
        // (Nothing of it yet, or no room for it just now: the pictures are
        // kept, so that a window dragged larger and smaller across what it
        // needs does not have them made again at every turn.)
        let Some((look, place)) = look.zip(place) else {
            self.snowman.shown = None;
            return;
        };
        let view = self.snowman.view.get_or_insert_with(|| {
            let (width, height) = (snowman::WIDTH as u32, snowman::HEIGHT as u32);
            let (sprite, pixels) = self.scene.create_pixels(&self.gpu, width, height);
            View {
                sprite,
                pixels,
                drawn: None,
            }
        });
        if view.drawn != Some(look) {
            Scene::write_pixels(&self.gpu, &view.pixels, &snowman::picture(look));
            view.drawn = Some(look);
            self.snowman.made += 1;
        }
        // In the snow before it: as deep as the bank under its foot (not
        // under its arms) makes it, and never so deep that a small one
        // would be all under it. (In the snow's own pixels, which may be
        // larger than its own in a small window.)
        let size = place.pixel as f32;
        let foot = snowman::FOOT;
        let (from, to) = (
            place.left + foot.0 as f32 * size,
            place.left + foot.1 as f32 * size,
        );
        let wades = place.wades(self.bank_under(from, to) / place.grid as f32, look.form);
        let columns = place.columns();
        let lip = self.bank_lip(place.left, columns, 0, wades);
        if let Some(lip) = &lip {
            if (self.snowman.wade.as_ref())
                .is_some_and(|wade| wade.pixels.width() != columns as u32)
            {
                self.snowman.wade = None;
            }
            let wade = self.snowman.wade.get_or_insert_with(|| {
                let (width, height) = (columns as u32, WADES as u32);
                let (sprite, pixels) = self.scene.create_pixels(&self.gpu, width, height);
                Wade {
                    sprite,
                    pixels,
                    drawn: None,
                }
            });
            if wade.drawn.as_ref() != Some(lip)
                && let Some(rgba) = self.lip_picture(lip, WADES)
                && let Some(wade) = &mut self.snowman.wade
            {
                Scene::write_pixels(&self.gpu, &wade.pixels, &rgba);
                wade.drawn = Some(lip.clone());
            }
        }
        self.snowman.shown = Some(Shown {
            look,
            place,
            wades: if lip.is_some() { wades } else { 0 },
        });
    }

    /// What has settled, with the snowman among it: straight after the
    /// bank along the bottom, and so under the plow, under whatever the
    /// bank passes behind and is drawn over it again, and under those who
    /// cross the bottom, who come after all of this. `tiles` are the
    /// frame's own: where any of them is in the snowman's place, the
    /// frame is drawn without it. After it comes the snow before its
    /// foot, a tile of its own. It is only a picture.
    pub(super) fn snowman_among<'a>(
        &'a self,
        mut settled: Vec<(&'a TileGpu, TileParams)>,
        tiles: &[(&TileGpu, TileParams)],
    ) -> Vec<(&'a TileGpu, TileParams)> {
        let standing = &self.snowman;
        let Some((shown, view)) = standing.shown.zip(standing.view.as_ref()) else {
            standing.taken.set(false);
            return settled;
        };
        let place = shown.place;
        // (The sessions' windows are not in its way: it stands in front of
        // the corner of the one there.)
        let window = |tile: &TileGpu| {
            self.slots
                .iter()
                .any(|slot| std::ptr::eq(tile, &slot.pane_tile))
        };
        let taken = (tiles.iter())
            .filter(|(tile, _)| !window(tile))
            .filter_map(|(_, p)| drift::stands(self.viewport, p))
            .any(|patch| meets(&patch, place.bounds()));
        standing.taken.set(taken);
        if taken {
            return settled;
        }
        let plain = |(left, top): (f32, f32), (wide, high): (f32, f32)| {
            let size = Vec2::new(wide, high);
            TileParams::plain((Vec2::new(left, top) + size / 2.0).extend(0.0), size)
        };
        let (from, to) = place.bounds();
        let size = (to.0 - from.0, to.1 - from.1);
        let mut mine = vec![(&view.sprite, plain(from, size))];
        if let Some(wade) = standing.wade.as_ref().filter(|_| shown.wades > 0) {
            // (On the bank's own rows and columns, from the bottom edge up.)
            let grid = place.grid as f32;
            let (wide, high) = (place.columns() as f32 * grid, WADES as f32 * grid);
            mine.push((&wade.sprite, plain((from.0, to.1 - high), (wide, high))));
        }
        let after = self.settling.after_the_bank(&settled);
        settled.splice(after..after, mine);
        settled
    }

    /// For tests: have the snowman look as a step says, whatever the
    /// weather (`mound`, `ball`, `two`, `head`, `coal`, `carrot`, `arms`,
    /// `scarf`, each with all that comes before it; `slumped`, `tilted`
    /// and `heap`, of one that had everything; `:hat` after any that has
    /// a head, with the hat; `finished`, the scarf and the hat; `none`,
    /// nothing of it), or `auto`, as the weather has made it again;
    /// `next:PHASE` puts the snow at the next moment the weather has it in
    /// that phase of its time (`waiting`, before the first storm;
    /// `building`, with the mound there; `finished`; `thawing`, the
    /// moment a plow on time has crossed, past the moment the plow sets
    /// out, so that none comes (but one crossing as the step is taken is
    /// waited for); `gone`), as `snow:` steps put it. Where there can be none (it is not the season, the snow is
    /// off, the window cannot be seen, the strip under the windows has no
    /// room for it) a look asked for says so: a test that asks for a snowman and
    /// gets none must not pass for it. (A frame may still leave it out,
    /// for something of the window that is in its place: `dump` says
    /// what the last frame drew.)
    pub fn snowman_command(&mut self, command: &str) -> Result<()> {
        let stand = match order(command)? {
            Order::Weather => {
                self.snowman.forced = None;
                return Ok(());
            }
            Order::Next(phase) => {
                let clock = self.snow.clock();
                let seed = clock.seed();
                let at = snowman::Snowman::next(seed, clock.fallen(), phase).ok_or_else(|| {
                    match phase {
                        Phase::Waiting => anyhow::anyhow!(
                            "snowman:{command}: it waits only before the first storm, and the snow is past that"
                        ),
                        _ => anyhow::anyhow!("snowman:{command}: not within two days of snow"),
                    }
                })?;
                self.snow.put(snow::Clock::at(seed, at));
                self.snowman.forced = None;
                return Ok(());
            }
            Order::Stand(look) => look,
        };
        if stand.is_some() {
            if let Some(grounded) = self.snowman_grounded() {
                anyhow::bail!(
                    "snowman:{command}: there is no snowman: {} (it stands in November, December and January, HEXCODE_MONTH in a development build, with Snow on, in a window that can be seen)",
                    grounded.why()
                );
            }
            if let Err(none) = self.snowman_corner().place() {
                anyhow::bail!(
                    "snowman:{command}: there is no room for it: {}",
                    why_no_room(none)
                );
            }
        }
        self.snowman.forced = Some(stand);
        Ok(())
    }

    /// What the snowman is, where it stands or why it is not shown, and
    /// what it has cost, in a line, for diagnostics. What it is, is as
    /// the snow has it now and as the last frame saw the plow; what the
    /// last frame drew is said too (a frame drawn before the snow was put
    /// elsewhere drew what it was then).
    pub(super) fn describe_snowman(&self) -> String {
        if let Some(grounded) = self.snowman_grounded() {
            return format!("snowman: none: {}", grounded.why());
        }
        let clock = self.snow.clock();
        let life = self.snowman.snowman.seen(clock);
        let said = |look: Option<Look>| look.map_or("nothing".to_owned(), |look| look.describe());
        let is = match self.snowman.forced {
            Some(forced) => format!(
                "{} (a step has it so; by the weather: {})",
                said(forced),
                said(life.look())
            ),
            None => said(life.look()),
        };
        let s = self.scale;
        let place = match self.snowman_corner().place() {
            Ok(place) => {
                let ((left, top), (right, bottom)) = place.bounds();
                format!(
                    "its place is {:.0},{:.0} to {:.0},{:.0} points",
                    left / s,
                    top / s,
                    right / s,
                    bottom / s,
                )
            }
            Err(none) => format!("not shown: {}", why_no_room(none)),
        };
        let drew = match self.snowman.shown {
            Some(_) if self.snowman.taken.get() => {
                "none (something in the window was in its place)".to_owned()
            }
            Some(shown) => format!(
                "{}, up to {} of its pixels deep in the snow",
                shown.look.describe(),
                shown.wades,
            ),
            None => "none".to_owned(),
        };
        format!(
            "snowman: {is}; {place}; {}; the last frame drew: {drew}; picture made {} times, {} storms worked out",
            life.describe(),
            self.snowman.made,
            self.snowman.snowman.worked(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn it_keeps_clear_of_the_stack_and_the_tags_however_the_window_is_laid_out() {
        let (mut stands, mut gone, mut big) = (0, 0, 0);
        for scale in [1.0f32, 1.5, 2.0] {
            for points in [
                (400.0, 300.0),
                (700.0, 450.0),
                (800.0, 500.0),
                (1000.0, 700.0),
                (1300.0, 800.0),
                (1500.0, 950.0),
                (2560.0, 1440.0),
                (3000.0, 620.0),
            ] {
                let viewport = ((points.0 * scale) as u32, (points.1 * scale) as u32);
                let (width, height) = (viewport.0 as f32, viewport.1 as f32);
                // (Text of thirteen points, the usual size, is the second
                // of these; the first is smaller and the others larger.)
                for (inset, columns, larger) in [
                    (28.0, 1, 0.7),
                    (0.0, 1, 0.9),
                    (28.0, 1, 0.9),
                    (28.0, 2, 0.9),
                    (28.0, 1, 1.0),
                    (28.0, 2, 1.6),
                ] {
                    let cell = cell(scale, larger);
                    let l = Layout::new(viewport, scale, inset * scale, cell, columns);
                    let label = cell.width as f32 * l.label_scale;
                    let what = format!("{viewport:?} at {scale}, {inset} {columns} {larger}");
                    let place = match corner(&l, viewport, scale, label).place() {
                        Ok(place) => place,
                        Err(none) => {
                            // Only in a window too small for it.
                            assert!(points.0 <= 800.0, "{what}: {none:?}");
                            gone += 1;
                            continue;
                        }
                    };
                    stands += 1;
                    let (from, to) = place.bounds();
                    let grid = place.grid as f32;
                    assert_eq!(grid, (2.0 * scale).round(), "{what}");
                    // In the window, on its bottom edge, on the bank's own
                    // pixels, and never more than three tenths of it high.
                    assert!(from.0 >= 0.0 && to.0 <= width, "{what}");
                    assert_eq!(to.1, height, "{what}");
                    assert_eq!(from.0 % grid, 0.0, "{what}");
                    assert!(to.1 - from.1 <= height * 0.3, "{what}");
                    assert_eq!(to.1 - from.1, snowman::HEIGHT as f32 * place.pixel as f32);
                    // Not past the right-hand window's right edge.
                    let windows = l.centers.map(|(x, y)| {
                        let half = (l.tile.0 / 2.0, l.tile.1 / 2.0);
                        ((x - half.0, y - half.1), (x + half.0, y + half.1))
                    });
                    assert!(to.0 <= windows[1].1.0, "{what}");
                    // Right of the stack's column: of its previews, and of
                    // the button under them wherever the stack ends.
                    assert!(from.0 >= l.preview_left + l.preview_w, "{what}");
                    assert!(from.0 >= l.stack_w, "{what}");
                    // Right of the tag under either window, which begins
                    // where its window does: of its twelve cells and one
                    // more for what is around them.
                    let tag = windows[1].0.0 + 6.0 * scale + 13.0 * label;
                    assert!(from.0 >= tag, "{what}");
                    // A hundred and eighteen points high where there is
                    // room: seven tenths of the bank's pixels, made whole.
                    big += usize::from(place.pixel as f32 == (grid * 0.7).round());
                }
            }
        }
        assert_eq!(stands + gone, 3 * 8 * 6);
        assert!(
            stands >= 3 * 8 * 5 && big > stands / 2,
            "{stands} {gone} {big}"
        );
    }

    #[test]
    fn a_frame_with_anything_in_its_place_is_one_it_is_not_in() {
        let viewport = (2600, 1600);
        let l = Layout::new(viewport, 2.0, 56.0, cell(2.0, 0.9), 1);
        let place = corner(&l, viewport, 2.0, 16.0).place().unwrap();
        let bounds = place.bounds();
        let tile = |center: (f32, f32), size: (f32, f32)| {
            let center = Vec2::from(center).extend(0.0);
            TileParams::plain(center, Vec2::from(size))
        };
        let there =
            |p: TileParams| drift::stands(viewport, &p).is_some_and(|patch| meets(&patch, bounds));
        // The window behind it meets its place (it stands in front of its
        // corner: the frame leaves the sessions' windows out of this); the
        // tag at the other end of the strip does not.
        let (x, y) = l.centers[0];
        assert!(there(tile((x, y), l.tile)));
        let under = y + l.tile.1 / 2.0 + 30.0;
        assert!(!there(tile(
            (x - l.tile.0 / 2.0 + 100.0, under),
            (180.0, 40.0)
        )));
        // A preview dragged down to the corner is, and so is a tag that
        // reaches under it; one that cannot be seen is not.
        let ((left, top), (right, bottom)) = bounds;
        let middle = ((left + right) / 2.0, (top + bottom) / 2.0);
        assert!(there(tile(middle, (300.0, 200.0))));
        assert!(there(tile((left - 50.0, middle.1), (102.0, 40.0))));
        assert!(!there(tile((left - 50.0, middle.1), (100.0, 40.0))));
        let unseen = TileParams {
            opacity: 0.0,
            ..tile(middle, (300.0, 200.0))
        };
        assert!(!there(unseen));
    }

    #[test]
    fn a_snowman_step_is_read_whole_or_not_at_all() {
        assert_eq!(order("auto").unwrap(), Order::Weather);
        assert_eq!(order("none").unwrap(), Order::Stand(None));
        assert_eq!(
            order("mound").unwrap(),
            Order::Stand(Look::named("mound", false))
        );
        assert_eq!(
            order("head:hat").unwrap(),
            Order::Stand(Look::named("head", true))
        );
        assert_eq!(
            order("finished").unwrap(),
            Order::Stand(Look::named("scarf", true))
        );
        assert_eq!(
            order("heap:hat").unwrap(),
            Order::Stand(Look::named("heap", true))
        );
        assert_eq!(order("next:gone").unwrap(), Order::Next(Phase::Gone));
        assert_eq!(order("next:waiting").unwrap(), Order::Next(Phase::Waiting));
        for wrong in [
            "next",
            "next:",
            "next:ending",
            "next:resting",
            "next:gone:1",
            "",
            "snowman",
            "hat",
            "mound:hat",
            "two:hat",
            "head:cap",
            "head:hat:hat",
            "auto:1",
            "none:hat",
            "finished:1",
        ] {
            assert!(order(wrong).is_err(), "{wrong}");
        }
    }
}
