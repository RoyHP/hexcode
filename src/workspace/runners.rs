//! What crosses the bottom of the window now and then (see `runners`), as
//! the window keeps and draws it: the visit under way, and a picture for
//! each frame of each figure in it, made once for the visit the first
//! time it is shown and kept until the visit is over. The figures stand on
//! the bank along the bottom as the last frame drew it (following it up
//! and down smoothly, see `runners::Glide`), in front of it and of the tag
//! under the window, and are drawn with the settled snow: over the
//! windows' shadows and under a panel that is open.
//!
//! Nothing here asks for a frame but a visit under way, and that only
//! while something in it moves; between visits, one wake-up at the moment
//! the next is due.

use super::*;
use crate::runners::{self, Cue, Figure, Glide, Kind, Shape};

/// What a `runner:` step of a test asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    /// Set one out now, by a seed.
    Go(Kind, u64),
    /// Keep the one under way so far through, for a picture.
    At(f32),
    Off,
    /// Say when the next is due, or have it due so many seconds from now.
    Due(Option<f64>),
}

/// Read a `runner:` step. Anything after what it takes is a mistake, and
/// said to be.
fn order(command: &str) -> Result<Order> {
    let usage =
        || anyhow::anyhow!("runner:reindeer|penguins|chase[:SEED]|at:FRACTION|off|due[:SECONDS]");
    let mut parts = command.split(':');
    let first = parts.next().unwrap_or_default();
    let order = match first {
        "at" => Order::At(drift::held_at(parts.next().ok_or_else(usage)?)?),
        "off" => Order::Off,
        "due" => {
            let secs: Option<f64> = parts.next().map(str::parse).transpose()?;
            if secs.is_some_and(|secs| !(secs.is_finite() && secs >= 0.0)) {
                anyhow::bail!("runner:{command}: SECONDS is how long until the next comes, from 0");
            }
            Order::Due(secs)
        }
        name => {
            let kind = Kind::named(name).ok_or_else(usage)?;
            let seed = parts.next().map(str::parse).transpose()?.unwrap_or(1);
            Order::Go(kind, seed)
        }
    };
    match parts.next() {
        Some(_) => Err(usage()),
        None => Ok(order),
    }
}

/// One frame of one figure, as a picture: which, and its tile. Each
/// figure has pictures of its own, though two penguins in the same pose
/// look alike: a tile is drawn in one place a frame, so one shared between
/// two of them would show only one.
struct Picture {
    of: (Shape, usize, usize, bool),
    sprite: TileGpu,
    /// (Kept for as long as the tile draws from it.)
    _pixels: wgpu::Texture,
}

/// The visits, the pictures of the one under way, and how high each of
/// its figures stands (by its shape and which of the visit's it is).
pub(super) struct Visitors {
    runners: runners::Runners,
    pictures: Vec<Picture>,
    glides: Vec<((Shape, usize), Glide)>,
}

impl Visitors {
    pub(super) fn new(hourly: bool) -> Self {
        Self {
            runners: runners::Runners::new(runners::SEED, hourly),
            pictures: Vec::new(),
            glides: Vec::new(),
        }
    }

    /// Whether a visit is under way.
    pub(super) fn busy(&self) -> bool {
        self.runners.busy()
    }

    /// What tells a figure's picture from every other drawn in the same
    /// frame: its shape, which of the visit's it is, and its pose.
    fn pictured(figure: &Figure) -> (Shape, usize, usize, bool) {
        (figure.shape, figure.id, figure.frame, figure.mirrored)
    }

    fn picture(&self, figure: &Figure) -> Option<&Picture> {
        let of = Self::pictured(figure);
        self.pictures.iter().find(|picture| picture.of == of)
    }

    /// How high a figure stands, if it has been placed yet. The snow a
    /// penguin throws up is as high as its penguin.
    fn glide(&self, figure: &Figure) -> Option<Glide> {
        let shape = match figure.shape {
            Shape::Spray => Shape::Penguin,
            shape => shape,
        };
        let of = (shape, figure.id);
        self.glides
            .iter()
            .find(|(at, _)| *at == of)
            .map(|(_, glide)| *glide)
    }
}

/// Whether a figure where it is would be drawn over any of what stands in
/// the window.
fn in_the_way(left: f32, top: f32, size: Vec2, there: &[snow::Patch]) -> bool {
    there.iter().any(|patch| {
        patch.from.0 < left + size.x
            && patch.to.0 > left
            && patch.from.1 < top + size.y
            && patch.to.1 > top
    })
}

impl Workspace {
    /// Why nothing may cross the bottom now, if nothing may: as for the
    /// sleigh, but a window too small for them is a matter for each visit.
    fn runners_grounded(&self) -> Option<santa::Grounded> {
        sleigh_grounded(
            snow::in_season(),
            self.options.config.snow,
            true,
            self.window_visible,
        )
    }

    /// The bottom of the window as a visit has it: the band under the
    /// sessions' windows (and under the button below the stack, where that
    /// is lower), and the tag under the focused window.
    fn runner_band(&self) -> runners::Band {
        let l = &self.layout;
        let button = self.new_button_params();
        let button = button.center.y + button.size.y / 2.0;
        let windows = l.centers.map(|(_, y)| y + l.tile.1 / 2.0);
        let lowest = windows.into_iter().fold(button, f32::max);
        let tag = self.tag_params(PROMPTS_TAG).map(|(_, p)| {
            let half = p.size.x / 2.0;
            (p.center.x - half, p.center.x + half)
        });
        runners::Band {
            viewport: self.viewport,
            room: self.viewport.1 as f32 - lowest,
            scale: self.scale,
            tag,
        }
    }

    /// Whether the pet is the dog and is out after the gingerbread man:
    /// then his place is empty.
    pub(super) fn pet_out(&self) -> bool {
        self.pet_skin() == pet::Skin::Shepherd && self.runners.runners.dog_out()
    }

    /// Whether the dog may go out after the gingerbread man: he is not the
    /// pet, or he is and is awake. (A chase due while he sleeps is missed.)
    fn dog_free(&self) -> bool {
        self.pet_skin() != pet::Skin::Shepherd
            || !self.options.config.pet
            || self.pet.as_ref().is_none_or(|view| !view.life.sleeping())
    }

    /// Let the visits' time pass: one may set out, or one under way go on
    /// or be over; have the pet do what a visit asks of it; and have a
    /// picture ready of every frame shown now, and each figure standing on
    /// the snow. Returns what the window is to do for them next: a frame
    /// when something moves, otherwise one at the moment something will,
    /// or the next is due.
    pub(super) fn tend_runners(&mut self, now: Instant) -> santa::Next {
        let grounded = self.runners_grounded();
        let wall = grounded.is_none().then(santa::Wall::now).flatten();
        let sleigh = &self.santa;
        let flights = |hour| visits::sleigh_flights(sleigh, hour);
        // The plow drives through whatever is on its way: a visit it meets
        // is over.
        if self.settling.plowing() {
            self.runners.runners.off(now);
        }
        // (The window is only looked over for a visit when there is one
        // under way or due: the snow draws many frames between visits.)
        let wanted = grounded.is_none() && self.runners.runners.wanted(wall, &flights);
        let stage = runners::Stage {
            band: wanted.then(|| self.runner_band()),
            clear: self.winter_stage_clear(),
            dog_free: self.dog_free(),
            flights: &flights,
        };
        let (next, cues) = self.runners.runners.tend(now, wall, grounded, &stage);
        let room = stage.band.map(|band| band.room);
        let skin = self.pet_skin();
        if let Some(view) = &mut self.pet {
            for cue in cues {
                match (cue, skin) {
                    (Cue::Reindeer, _) => {
                        view.life.remark(pet::When::Reindeer, "look");
                    }
                    (Cue::Chase, pet::Skin::Pixel) => {
                        view.life.remark(pet::When::Chase, "look");
                    }
                    // He is off: what he was saying goes with him.
                    (Cue::Off, pet::Skin::Shepherd) => view.life.dismiss(),
                    (Cue::Back, pet::Skin::Shepherd) => {
                        view.life.remark(pet::When::Chase, "hop");
                    }
                    _ => {}
                }
            }
        }
        let (Some(look), Some(room)) = (self.runners.runners.look(now), room) else {
            self.runners.pictures.clear();
            self.runners.glides.clear();
            return next;
        };
        let p = look.pixel as f32;
        let mut glides = Vec::new();
        for figure in &look.figures {
            let (width, height) = figure.shape.size();
            if figure.shape != Shape::Spray {
                let wide = width as f32 * p;
                let snow = self.bank_under(figure.x, figure.x + wide) / p;
                let most = runners::highest(room, height, look.pixel);
                let x = figure.x / p;
                let glide = match self.runners.glide(figure) {
                    Some(glide) => glide.on(snow, most, x),
                    None => Glide::new(snow, most, x),
                };
                glides.push(((figure.shape, figure.id), glide));
            }
            if self.runners.picture(figure).is_some() {
                continue;
            }
            let (sprite, pixels) = self
                .scene
                .create_pixels(&self.gpu, width as u32, height as u32);
            let rgba = runners::picture(figure.shape, figure.frame, figure.mirrored);
            Scene::write_pixels(&self.gpu, &pixels, &rgba);
            self.runners.pictures.push(Picture {
                of: Visitors::pictured(figure),
                sprite,
                _pixels: pixels,
            });
        }
        self.runners.glides = glides;
        next
    }

    /// Where each figure of the visit under way stands: its top-left
    /// corner and size, in physical pixels, as `tend_runners` last placed
    /// it on the snow.
    fn runner_places(&self, now: Instant) -> Vec<(Figure, Vec2, Vec2)> {
        let Some(look) = self.runners.runners.look(now) else {
            return Vec::new();
        };
        let pixel = look.pixel as f32;
        let mut places = Vec::new();
        for figure in look.figures {
            let (wide, high) = figure.shape.size();
            let size = Vec2::new(wide as f32, high as f32) * pixel;
            // The snow a penguin throws up is only where there is snow.
            if figure.shape == Shape::Spray && self.bank_under(figure.x, figure.x + size.x) < pixel
            {
                continue;
            }
            let lift = self.runners.glide(&figure).map_or(0.0, |glide| glide.lift);
            let top = self.viewport.1 as f32 - lift * pixel - size.y;
            places.push((figure, Vec2::new(figure.x, top), size));
        }
        places
    }

    /// The figures of the visit under way, to draw with the settled snow,
    /// in front of it. Each is left out of a frame in which something in
    /// the window is where it would be, but for the tag under the window,
    /// which it passes in front of.
    pub(super) fn runner_tiles<'a>(
        &'a self,
        now: Instant,
        tiles: &[(&'a TileGpu, TileParams)],
    ) -> Vec<(&'a TileGpu, TileParams)> {
        if !self.runners.busy() {
            return Vec::new();
        }
        let tag = self.tags[PROMPTS_TAG].as_ref().map(|tag| &tag.tile);
        let passed = |tile: &TileGpu| tag.is_some_and(|tag| std::ptr::eq(tile, tag));
        let fixed: Vec<snow::Patch> = tiles
            .iter()
            .filter(|(tile, _)| !passed(tile))
            .filter_map(|(_, p)| drift::stands(self.viewport, p))
            .collect();
        self.runner_places(now)
            .into_iter()
            .filter(|(_, at, size)| !in_the_way(at.x, at.y, *size, &fixed))
            .filter_map(|(figure, at, size)| {
                let picture = self.runners.picture(&figure)?;
                let center = at + size / 2.0;
                Some((&picture.sprite, TileParams::plain(center.extend(0.0), size)))
            })
            .collect()
    }

    /// For tests: `reindeer`, `penguins` or `chase` sets one out now
    /// (`:SEED` after it gives which way it goes and the rest of what a
    /// seed gives), `at:FRACTION` keeps the one under way that far through
    /// for a picture (0 is when it sets out, 1 when it is over), and `off`
    /// puts it away. `due` says when the next is due by the clock, and
    /// `due:SECONDS` has them come by the clock from now on, as in the
    /// app, the next that many seconds from now. Where nothing can come
    /// (it is not the season, the snow is off, the window cannot be seen,
    /// there is no room under the windows) a visit asked for says so.
    /// Returns what there is to say.
    pub fn runner_command(&mut self, command: &str) -> Result<Option<String>> {
        let now = Instant::now();
        let held = match order(command)? {
            Order::Off => {
                self.runners.runners.off(now);
                return Ok(None);
            }
            Order::At(along) => {
                if !self.runners.runners.hold(along) {
                    anyhow::bail!("runner:{command}: nothing is crossing to be kept");
                }
                return Ok(None);
            }
            Order::Due(secs) => {
                let wall = santa::Wall::now()
                    .ok_or_else(|| anyhow::anyhow!("this Mac's clock cannot be read"))?;
                let sleigh = &self.santa;
                let flights = |hour| visits::sleigh_flights(sleigh, hour);
                if let Some(secs) = secs {
                    self.runners.runners.due_in(wall, secs, &flights);
                }
                let line = match self.runners.runners.next(Some(wall), &flights) {
                    Some((wait, kind)) => {
                        format!("runner: next is the {} in {wait:.0}s", kind.name())
                    }
                    None => "runner: none come by the clock (runner:due:SECONDS has them come)"
                        .to_owned(),
                };
                return Ok(Some(line));
            }
            Order::Go(kind, seed) => (kind, seed),
        };
        let (kind, seed) = held;
        if let Some(grounded) = self.runners_grounded() {
            anyhow::bail!(
                "runner:{command}: nothing can cross: {} (they come in November, December and January, HEXCODE_MONTH in a development build, with Snow on, in a window that can be seen)",
                grounded.why()
            );
        }
        if kind == Kind::Chase && !self.dog_free() {
            anyhow::bail!("runner:{command}: the dog is asleep in his place, and stays there");
        }
        let band = self.runner_band();
        if !self.runners.runners.start(now, kind, seed, &band, None) {
            anyhow::bail!(
                "runner:{command}: the {} cannot come: the band under the windows is {:.1} points high and it needs {:.1}",
                kind.name(),
                band.room / band.scale,
                band.needs(kind) / band.scale,
            );
        }
        Ok(None)
    }

    /// What is crossing the bottom of the window and where, when the next
    /// is due, or why none comes, in a line, for diagnostics.
    pub(super) fn describe_runners(&self) -> String {
        let now = Instant::now();
        let lift = self
            .runner_places(now)
            .into_iter()
            .find(|(figure, ..)| figure.shape != Shape::Spray)
            .map(|(_, at, size)| self.viewport.1 as f32 - at.y - size.y);
        let sleigh = &self.santa;
        let flights = |hour| visits::sleigh_flights(sleigh, hour);
        let mut line = self.runners.runners.describe(
            now,
            santa::Wall::now(),
            self.runners_grounded(),
            self.scale,
            lift,
            &flights,
        );
        if self.pet_out() {
            line.push_str("; the pet's place is empty");
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runner_step_is_read_whole_or_not_at_all() {
        assert_eq!(order("reindeer").unwrap(), Order::Go(Kind::Reindeer, 1));
        assert_eq!(order("penguins:7").unwrap(), Order::Go(Kind::Penguins, 7));
        assert_eq!(order("chase:3").unwrap(), Order::Go(Kind::Chase, 3));
        assert_eq!(order("at:0.4").unwrap(), Order::At(0.4));
        assert_eq!(order("off").unwrap(), Order::Off);
        assert_eq!(order("due").unwrap(), Order::Due(None));
        assert_eq!(order("due:5").unwrap(), Order::Due(Some(5.0)));
        for wrong in [
            "",
            "sleigh",
            "reindeer:x",
            "reindeer:1:2",
            "at",
            "at:inf",
            "at:NaN",
            "off:1",
            "due:-1",
            "due:x",
            "due:1:2",
        ] {
            assert!(order(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_figure_is_in_the_way_only_of_what_it_overlaps() {
        let patch = snow::Patch {
            from: (100.0, 100.0),
            to: (200.0, 150.0),
        };
        let size = Vec2::new(40.0, 20.0);
        assert!(in_the_way(150.0, 140.0, size, &[patch]));
        assert!(!in_the_way(200.0, 140.0, size, &[patch]));
        assert!(!in_the_way(150.0, 150.0, size, &[patch]));
        assert!(!in_the_way(150.0, 140.0, size, &[]));
    }
}
