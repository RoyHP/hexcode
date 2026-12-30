//! The visitors (see `crate::perch`) as the window keeps and draws them:
//! the bird and the owl with the snow that has settled, in front of
//! everything in the window and under a panel that is open; the elf with
//! the falling snow,
//! behind everything, so that the window he peeks from hides the rest of
//! him.
//!
//! The window is only looked over for them while one is here or due, and
//! their pictures are only kept while one is here: every frame of it, the
//! ways it can face, put into textures once when it comes.

use super::*;
use crate::perch::{self, Around, Cover, Kind, Look, Owner, Who};
use crate::pet;
use crate::santa::present::Block;

/// Every frame of a visitor, as it faces: for a bird or the owl, which turn
/// about, either way (frame `n` facing right at `2n`, turned over at `2n + 1`);
/// for the elf, who faces one way all his peek, that way only (frame `n`
/// at `n`).
type Pictures = Vec<(TileGpu, wgpu::Texture)>;

/// The visitors and their pictures.
#[derive(Default)]
pub(super) struct Perches {
    perching: perch::Perching,
    bird: Option<(Kind, Pictures)>,
    elf: Option<(bool, Pictures)>,
    owl: Option<Pictures>,
}

impl Perches {
    /// Tell the queue which of them is on (see `Perching::tell`): the elf
    /// while he peeks, a bird while it flies in and lands, and either
    /// while it is still finding its place. Not a bird sitting on its
    /// edge, nor one flying off.
    pub(super) fn tell(&self, now: Instant, facts: &mut crate::turns::Facts) {
        self.perching.tell(now, facts);
    }

    /// For tests: one falls due now, and comes when it is its turn.
    pub(super) fn book(
        &mut self,
        now: Instant,
        who: Who,
        seed: u64,
        turns: &mut crate::turns::Turns,
    ) {
        self.perching.book(now, who, seed, turns);
    }

    /// When the next falls due by the clock, in seconds from now, and
    /// which it is.
    pub(super) fn next_due(&self, hourly: bool) -> Option<(f64, &'static str)> {
        self.perching.next(santa::Wall::now(), hourly)
    }

    /// Where a bird sits, if one does, and the owl (see `Perching::sits`):
    /// in physical pixels, a bird's picture and the room above it it hops
    /// into, the room the owl takes. A present comes down clear of them
    /// (see `Workspace::tend_present`).
    pub(super) fn sits(&self, now: Instant, scale: f32) -> Vec<Block> {
        self.perching.sits(now, perch::pixel(scale))
    }
}

/// What a frame found for them: the window as they find it, and how each
/// is to be drawn in it.
pub(super) type Seen = Option<(Around, perch::Looks)>;

/// A tile as a frame draws it.
type Tile<'a> = (&'a TileGpu, TileParams);

/// A visitor's tile, as it looks: its picture for the frame and the way
/// it faces, at its place.
fn tile<'a>(look: &Look, pictures: &'a Pictures, turns: bool) -> Option<Tile<'a>> {
    let index = if turns {
        look.frame * 2 + usize::from(look.mirrored)
    } else {
        look.frame
    };
    let (sprite, _) = pictures.get(index)?;
    let Block { from, to } = look.bounds();
    let size = Vec2::new(to.0 - from.0, to.1 - from.1);
    let center = Vec2::new(from.0, from.1) + size / 2.0;
    Some((sprite, TileParams::plain(center.extend(0.0), size)))
}

/// The pictures of a visitor: facing either way, or (with `facing`) only
/// that way.
fn pictures(
    scene: &Scene,
    gpu: &Gpu,
    who: Who,
    facing: Option<bool>,
    picture: impl Fn(usize, bool) -> Vec<u8>,
) -> Pictures {
    let ways: Vec<bool> = facing.map_or(vec![false, true], |turned| vec![turned]);
    (0..perch::frames(who))
        .flat_map(|frame| ways.iter().map(move |turned| (frame, *turned)))
        .map(|(frame, turned)| {
            let (wide, high) = perch::frame_size(who, frame);
            let (sprite, pixels) = scene.create_pixels(gpu, wide as u32, high as u32);
            Scene::write_pixels(gpu, &pixels, &picture(frame, turned));
            (sprite, pixels)
        })
        .collect()
}

impl Perches {
    /// Whether the elf comes, as the last frame told them.
    #[cfg(test)]
    pub(super) fn of_christmas(&self) -> bool {
        self.perching.comes(Who::Elf)
    }
}

impl Workspace {
    /// Why there can be no visitor now, if there cannot: they come in the
    /// season for snow, with the snow turned on, to a window that can be
    /// seen.
    fn perch_grounded(&self) -> Option<santa::Grounded> {
        sleigh_grounded(
            self.in_winter(),
            self.options.config.snow,
            true,
            self.window_visible,
        )
    }

    /// Let the visitors' time pass, and have the pictures of those here
    /// ready; returns what they need next: frames while one moves, a frame
    /// when a sitting bird next does something, and otherwise one at the
    /// moment the next visit is due. Nothing at all out of season, with the
    /// snow off, or while the window cannot be seen.
    pub(super) fn tend_perch(&mut self, now: Instant) -> santa::Next {
        let grounded = self.perch_grounded();
        let wall = grounded.is_none().then(santa::Wall::now).flatten();
        let pointer = (self.mouse_inside && !self.panel_open()).then(|| self.mouse.into());
        let pixel = perch::pixel(self.scale);
        let by_clock = self.options.sleigh_by_clock;
        let christmas = self.in_christmas();
        let turns = &mut self.turns.turns;
        let perches = &mut self.perches;
        perches.perching.keep_christmas(christmas);
        let next = perches
            .perching
            .tend(now, wall, grounded, by_clock, pointer, pixel, turns);
        let bird = perches.perching.bird_kind();
        if bird.is_none() {
            perches.bird = None;
        } else if perches.bird.as_ref().map(|(kind, _)| *kind) != bird
            && let Some(kind) = bird
        {
            let made = pictures(
                &self.scene,
                &self.gpu,
                Who::Bird,
                None,
                |frame, mirrored| perch::bird_picture(kind, frame, mirrored),
            );
            perches.bird = Some((kind, made));
        }
        let elf = perches.perching.elf_turned();
        if elf.is_none() {
            perches.elf = None;
        } else if perches.elf.as_ref().map(|(turned, _)| *turned) != elf
            && let Some(turned) = elf
        {
            let made = pictures(
                &self.scene,
                &self.gpu,
                Who::Elf,
                Some(turned),
                perch::elf_picture,
            );
            perches.elf = Some((turned, made));
        }
        if !perches.perching.owl_here() {
            perches.owl = None;
        } else if perches.owl.is_none() {
            let made = pictures(&self.scene, &self.gpu, Who::Owl, None, perch::owl_picture);
            perches.owl = Some(made);
        }
        // The pet, awake, now and then says something of the owl that has
        // just landed: not over it, though, for its word bubble would hide
        // the owl it speaks of. Then it only looks.
        let pixel = perch::pixel(self.scale);
        if self.perches.perching.owl_landed(now) == Some(true)
            && let Some(view) = &mut self.pet
            && view.life.remark(pet::When::Owl, "look")
            && let Some((_, at, size, _)) = self.pet_bubble()
        {
            // (With a little room for the bubble's tail, below it.)
            let bubble = Block {
                from: (at.x, at.y),
                to: (at.x + size.x, at.y + size.y + 4.0 * self.scale),
            };
            let seat = self.perches.perching.sits(now, pixel);
            let meets = |seat: &Block| {
                seat.from.0 < bubble.to.0
                    && bubble.from.0 < seat.to.0
                    && seat.from.1 < bubble.to.1
                    && bubble.from.1 < seat.to.1
            };
            if seat.iter().any(meets)
                && let Some(view) = &mut self.pet
            {
                view.life.dismiss();
            }
        }
        next
    }

    /// The window as the visitors find it, given the tiles this frame
    /// draws in it: the edges in it and all that is to be kept clear of (the
    /// presents, `present`, among it, but for those that float), and the windows and previews there are to hide
    /// behind, whole and at rest. While a panel is open over the windows,
    /// only which sessions there are: no edge to land on or peek from.
    pub(super) fn perch_survey(
        &self,
        tiles: &[(&TileGpu, TileParams)],
        present: &[santa::present::Look],
    ) -> Around {
        if self.panel_open() {
            let sessions = self.slots.iter().map(|slot| slot.session.id).collect();
            return Around {
                ground: santa::present::Ground {
                    sessions,
                    ..Default::default()
                },
                viewport: self.viewport,
                ..Around::default()
            };
        }
        // The pet's word bubble, its tail and its words only pass over the
        // window (see `Around::passing`).
        let words = |tile: &TileGpu| {
            self.pet.as_ref().is_some_and(|view| {
                std::ptr::eq(tile, &view.bubble)
                    || std::ptr::eq(tile, &view.tail)
                    || view
                        .words
                        .as_ref()
                        .is_some_and(|words| std::ptr::eq(tile, &words.tile))
            })
        };
        let (passing, staying): (Vec<_>, Vec<_>) =
            tiles.iter().copied().partition(|(tile, _)| words(tile));
        let passing = passing
            .iter()
            .filter_map(|(_, p)| tile_block(self.viewport, p))
            .collect();
        let mut ground = self.window_ground(&staying);
        let at_rest = (present.iter()).filter(|look| !look.over && !look.floats());
        ground.taken.extend(at_rest.map(|look| look.bounds()));
        // The title bar is not taken as a whole after all: only its buttons
        // are. It has nothing else in it, and the elf
        // coming up from behind a window's top, or a bird's head as it
        // hops, may show there.
        let width = self.viewport.0 as f32;
        let bar = Block {
            from: (0.0, 0.0),
            to: (width, self.top_inset),
        };
        if self.top_inset > 0.0 {
            ground.taken.retain(|block| *block != bar);
            ground.taken.push(Block {
                from: (0.0, 0.0),
                to: (
                    WINDOW_BUTTONS.x * self.scale,
                    self.top_inset.max(WINDOW_BUTTONS.y * self.scale),
                ),
            });
        }
        // A window, or a preview, that is whole and in place: one on its
        // way, being dragged, or cut off at the edge of a scrolled stack
        // is not to hide behind.
        let dragged = self.drag.filter(|drag| drag.moved).map(|drag| drag.id);
        let owner = |tile: &TileGpu| {
            self.slots.iter().find_map(|slot| {
                let id = slot.session.id;
                if std::ptr::eq(tile, &slot.pane_tile) {
                    self.shown_pose(slot).map(|_| Owner::Window(id))
                } else if std::ptr::eq(tile, &slot.tile)
                    && Some(id) != dragged
                    && slot.motion.placed()
                {
                    Some(Owner::Preview(id))
                } else {
                    None
                }
            })
        };
        let covers = tiles
            .iter()
            .filter(|(_, p)| p.opacity >= 0.999)
            .filter_map(|(tile, p)| {
                let owner = owner(tile)?;
                let corners = Scene::corners(self.viewport, p);
                let from = corners.iter().fold(Vec2::MAX, |least, at| least.min(*at));
                let to = corners.iter().fold(Vec2::MIN, |most, at| most.max(*at));
                let whole = p
                    .clip
                    .is_none_or(|(top, bottom)| from.y >= top && to.y <= bottom);
                whole.then_some(Cover {
                    owner,
                    from: from.into(),
                    to: to.into(),
                    radius: p.radius,
                })
            })
            .collect();
        Around {
            ground,
            passing,
            covers,
            viewport: self.viewport,
        }
    }

    /// The window as the visitors find it this frame, and how each is to
    /// be drawn: only on a frame that has a visitor to place, or one due
    /// (see `Perching::wants_survey`), and never while there can be none.
    pub(super) fn perch_seen(
        &self,
        now: Instant,
        tiles: &[(&TileGpu, TileParams)],
        present: &[santa::present::Look],
    ) -> Seen {
        if !self.perches.perching.wants_survey() || self.perch_grounded().is_some() {
            return None;
        }
        let around = self.perch_survey(tiles, present);
        let looks = self
            .perches
            .perching
            .looks(now, &around, perch::pixel(self.scale));
        Some((around, looks))
    }

    /// The tiles of the bird and the owl, and the elf's, where they are
    /// drawn this frame. They are only pictures: nothing that finds what is
    /// under the pointer knows of them.
    pub(super) fn perch_tiles(&self, seen: &Seen) -> (Vec<Tile<'_>>, Option<Tile<'_>>) {
        let Some((_, (bird, elf, owl))) = seen else {
            return (Vec::new(), None);
        };
        let perches = &self.perches;
        let owl = owl
            .as_ref()
            .zip(perches.owl.as_ref())
            .and_then(|(look, pictures)| tile(look, pictures, true))
            .map(|owl| self.tile_on_the_drift(owl));
        let bird = bird
            .as_ref()
            .zip(perches.bird.as_ref())
            .and_then(|(look, (_, pictures))| tile(look, pictures, true))
            .map(|bird| self.tile_on_the_drift(bird))
            .into_iter()
            .chain(owl)
            .collect();
        let elf = elf
            .as_ref()
            .zip(perches.elf.as_ref())
            .and_then(|(look, (_, pictures))| tile(look, pictures, false))
            .map(|elf| self.tile_behind_the_drift(elf));
        (bird, elf)
    }

    /// Keep what the frame just drawn found, for the next to go by.
    pub(super) fn perch_saw(&mut self, seen: Seen) {
        if let Some((around, ..)) = seen {
            self.perches.perching.saw(around, perch::pixel(self.scale));
        }
    }

    /// The window is hidden: a visit under way is over, and its pictures
    /// go with it.
    pub(super) fn perch_unseen(&mut self) {
        let perches = &mut self.perches;
        perches.perching.clear();
        perches.bird = None;
        perches.elf = None;
        perches.owl = None;
    }

    /// Whether the pointer, where it is now, is near enough a sitting bird
    /// to send it off: a frame is wanted, in which it goes. With no bird
    /// sitting, nothing is worked out, and no frame is asked for.
    pub(super) fn perch_noticed(&self) -> bool {
        self.mouse_inside
            && self.perches.perching.shy_of(
                Instant::now(),
                self.mouse.into(),
                perch::pixel(self.scale),
            )
    }

    /// For tests: have the next frame look the window over for them.
    pub fn survey_for_perch(&mut self) {
        self.perches.perching.ask_survey();
    }

    /// For tests. `bird[:SEED]` sends a bird now, the one the seed gives
    /// (`robin[:SEED]` and `cardinal[:SEED]` that one), `elf[:SEED]` the
    /// elf (`elf:SEED:left`, `right` or `top` from that side of a window),
    /// and `owl[:SEED]` the owl, whatever the hour; the seed has the rest
    /// (seed 1 if none is given). They come
    /// to the window as the frame drawn just before found it. `at:FRACTION`
    /// keeps the one sent last at that point of its visit, for a picture (0
    /// it has just set out, 1 it is just gone). `off` sends them away.
    /// `due[:SECONDS]` has them come by the clock from now on, as in the
    /// app, with the next due in that many seconds (two if none is given).
    /// Whatever cannot be done says so: a test that asks for one and gets
    /// none must not pass for it.
    pub fn perch_command(&mut self, command: &str) -> Result<()> {
        let usage = || {
            anyhow::anyhow!(
                "perch:bird[:SEED]|robin[:SEED]|cardinal[:SEED]|elf[:SEED[:left|right|top]]|owl[:SEED]|at:FRACTION|off|due[:SECONDS]"
            )
        };
        let parts: Vec<&str> = command.split(':').collect();
        let wrong = |what: &str| anyhow::anyhow!("perch:{command}: {what}");
        let pixel = perch::pixel(self.scale);
        let (who, kind) = match parts[..] {
            ["off"] => {
                self.perches.perching.clear();
                return Ok(());
            }
            ["at", part] => {
                let part = drift::held_at(part).map_err(|why| wrong(&why.to_string()))?;
                if !self.perches.perching.hold(part, pixel) {
                    return Err(wrong("no visitor is here to keep"));
                }
                return Ok(());
            }
            ["due"] | ["due", _] => {
                let secs: f64 = match parts.get(1) {
                    Some(secs) => secs
                        .parse()
                        .map_err(|_| wrong("SECONDS is how long until the next visit"))?,
                    None => 2.0,
                };
                if !(secs.is_finite() && secs >= 0.0) {
                    return Err(wrong("SECONDS is how long until the next visit"));
                }
                let wall = santa::Wall::now().ok_or_else(|| wrong("the clock cannot be read"))?;
                self.perches
                    .perching
                    .due_in(wall, secs)
                    .ok_or_else(|| wrong("no visit is due by the clock in the next day"))?;
                return Ok(());
            }
            ["bird", ..] => (Who::Bird, None),
            ["robin", ..] => (Who::Bird, Some(Kind::Robin)),
            ["cardinal", ..] => (Who::Bird, Some(Kind::Cardinal)),
            ["elf", ..] => (Who::Elf, None),
            ["owl", ..] => (Who::Owl, None),
            _ => return Err(usage()),
        };
        let seed = match parts.get(1) {
            Some(seed) => seed
                .parse()
                .map_err(|_| wrong("SEED is a whole number, 0 or more"))?,
            None => 1,
        };
        let side = match (who, parts.get(2)) {
            (Who::Elf, Some(side)) => Some(perch::Side::named(side).ok_or_else(usage)?),
            (_, Some(_)) => return Err(usage()),
            (_, None) => None,
        };
        if parts.len() > 3 {
            return Err(usage());
        }
        if let Some(grounded) = self.perch_grounded() {
            anyhow::bail!(
                "perch:{command}: no visitor can come: {} (they come in November, December and January, HEXCODE_MONTH in a development build, with Snow on, to a window that can be seen)",
                grounded.why()
            );
        }
        self.perches
            .perching
            .send(Instant::now(), who, seed, pixel, (kind, side))
            .map_err(|why| anyhow::anyhow!("perch:{command}: {why}"))
    }

    /// What the visitors are doing, in a line, for diagnostics.
    pub(super) fn describe_perch(&self) -> String {
        self.perches.perching.describe(
            Instant::now(),
            santa::Wall::now(),
            self.perch_grounded(),
            self.options.sleigh_by_clock,
            perch::pixel(self.scale),
            self.scale,
        )
    }
}
