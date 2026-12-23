//! Who calls at Valentine's (see `valentine::callers`), as the window keeps
//! and draws them: their queue, the window as they find it, and a picture
//! for each figure of the visit under way, made once for the visit the
//! first time it is shown.
//!
//! They are drawn over the windows and what stands under them, with the
//! settled snow of the winter, and under a panel that is open. But whatever
//! is typed or asked in a session's window, and every tag and button there
//! is, is in front of them: a figure that passes there is cut out, as a
//! flake is that passes behind a label, and nothing of it is drawn on
//! what is to be read or clicked. None of them takes a click.
//!
//! The window is looked over for them only while one is there or is about to
//! set out, and that is as the last frame had it. Out of the season, with
//! the theme off or the window not seen none of this is done.

use super::{strand::taken, *};
use crate::{
    pet::When,
    snow::Patch,
    valentine::callers::{self, Caller, Callers, Edge, Figure, Shape, Stage},
};

/// How high over an edge there is to be nothing for the lovebirds to land
/// there, in their own pixels, and how far from the ends of the edge they
/// keep.
const OVER_AN_EDGE: f32 = 17.0;
const EDGE_ENDS: f32 = 8.0;
/// How far round what is to be clicked a figure is cut out, in points.
const ROUND: f32 = 1.0;
/// How little of a tile may be seen, as it comes or goes, for it not to be in
/// front of them yet.
const HARDLY_SEEN: f32 = 0.05;

/// A figure's picture: what it is of, which it is of those that look the
/// same (a tile is drawn in one place a frame), and its tile.
struct Picture {
    of: (Shape, usize, bool),
    nth: usize,
    tile: TileGpu,
    /// (Kept for as long as the tile draws from it.)
    _pixels: wgpu::Texture,
}

/// The visits, as the window keeps them.
pub(super) struct Calls {
    pub(super) callers: Callers,
    queue: callers::Queue,
    /// The window as the last frame had it, while it is wanted; and whether
    /// a test's step has asked for it.
    pub(super) stage: Option<Stage>,
    asked: bool,
    /// And what was in front of them in that frame.
    pub(super) front: Vec<Patch>,
    /// The visit's figures as this frame draws them, and their pictures.
    pub(super) figures: Vec<Figure>,
    pictures: Vec<Picture>,
    /// Whether the pet has spoken of the visit under way.
    spoken: bool,
    /// Whether the pet is out, playing Cupid.
    pet_flies: bool,
}

impl Calls {
    pub(super) fn new(by_clock: bool) -> Self {
        Self {
            callers: Callers::new(callers::SEED, by_clock),
            queue: callers::Queue::new(callers::SEED),
            stage: None,
            asked: false,
            front: Vec::new(),
            figures: Vec::new(),
            pictures: Vec::new(),
            spoken: false,
            pet_flies: false,
        }
    }
}

/// The parts of a stretch that are left when those of others are taken out.
fn left_over((from, to): (f32, f32), others: impl Iterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
    let mut others: Vec<(f32, f32)> = others.collect();
    others.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut left, mut at) = (Vec::new(), from);
    for (start, end) in others {
        if start > at {
            left.push((at, start.min(to)));
        }
        at = at.max(end);
    }
    left.push((at, to));
    left.retain(|(from, to)| to > from);
    left
}

/// Whether a point is in a part of the window.
pub(super) fn meets((from, to): callers::Part, (x, y): (f32, f32)) -> bool {
    (from.0..to.0).contains(&x) && (from.1..to.1).contains(&y)
}

fn part(patch: &Patch) -> callers::Part {
    (patch.from, patch.to)
}

impl Workspace {
    /// Whether none can come.
    fn callers_grounded(&self) -> bool {
        self.valentine().is_none() || !self.window_visible
    }

    /// When something was last typed in this window: a key, what an input
    /// method composes, and all the while something is dictated.
    pub(super) fn typed_lately(&self, now: Instant) -> Option<Instant> {
        if !self.window_focused {
            return None;
        }
        let dictating = self.dictating_in(crate::popout::Win::Main);
        dictating.then_some(now).or(self.last_key)
    }

    /// Let the visits' time pass: one may set out, or the one under way go
    /// on or be over; and have a picture ready of every figure shown now.
    /// Returns what the window is to do for them next.
    pub(super) fn tend_callers(&mut self, now: Instant) -> santa::Next {
        let grounded = self.callers_grounded();
        let typed = self.typed_lately(now);
        let asking = !grounded && self.asks_something();
        let clock = self.season.clock();
        let pointer = (self.mouse_inside && !self.panel_open()).then(|| self.mouse.into());
        let world = callers::World {
            clock,
            grounded,
            typed,
            asking,
            pointer,
            day: self.valentine().map_or(0, |(_, day)| day),
        };
        let calls = &mut self.calls;
        if grounded && !calls.callers.wants_stage() && calls.pictures.is_empty() {
            // (Nothing was there, nothing is: the queue is told all the
            // same.)
            calls.callers.clear();
            calls.queue.tend(now, &calls.callers.facts(true));
            return santa::Next::Nothing;
        }
        calls.queue.tend(now, &calls.callers.facts(grounded));
        let stage = calls.stage.as_ref();
        let queue = &mut calls.queue;
        let next = calls.callers.tend(now, world, stage, queue);
        let settled = calls.queue.settle(now, &calls.callers.facts(grounded));
        let call = calls.callers.call();
        let scene = call.zip(stage).and_then(|(call, stage)| call.scene(stage));
        calls.figures = scene.map(|scene| scene.figures).unwrap_or_default();
        if call.is_none() {
            calls.pictures.clear();
            calls.spoken = false;
        }
        let mut alike: Vec<(Shape, usize, bool)> = Vec::new();
        for figure in &calls.figures {
            let of = (figure.shape, figure.frame, figure.mirrored);
            let nth = alike.iter().filter(|other| **other == of).count();
            alike.push(of);
            if !calls.pictures.iter().any(|p| p.of == of && p.nth == nth) {
                let canvas = figure.shape.picture(figure.frame, figure.mirrored);
                let (wide, high) = (canvas.width as u32, canvas.height as u32);
                let (tile, pixels) = self.scene.create_pixels(&self.gpu, wide, high);
                Scene::write_pixels(&self.gpu, &pixels, &canvas.rgba());
                calls.pictures.push(Picture {
                    of,
                    nth,
                    tile,
                    _pixels: pixels,
                });
            }
        }
        // The pet is gone from its place while it plays Cupid, and has
        // something to say when it is back.
        let flew = std::mem::replace(
            &mut calls.pet_flies,
            call.is_some_and(|call| call.by_the_pet()),
        );
        if flew
            && !calls.pet_flies
            && let Some(view) = &mut self.pet
        {
            view.life.remark(When::PlayedCupid, "cheer");
        }
        // The pet has a word for the bee, once the flower is there.
        let flower = |figure: &Figure| figure.shape == Shape::Flower;
        if !calls.spoken && calls.figures.iter().any(flower) {
            calls.spoken = true;
            if let Some(view) = &mut self.pet {
                view.life.remark(When::Flower, "look");
            }
        }
        match (next, settled) {
            (santa::Next::Flying, _) | (_, santa::Next::Flying) => santa::Next::Flying,
            (santa::Next::At(a), santa::Next::At(b)) => santa::Next::At(a.min(b)),
            (santa::Next::Nothing, other) | (other, santa::Next::Nothing) => other,
        }
    }

    /// Whether Claude is asking something in a window that is up.
    pub(super) fn asks_something(&self) -> bool {
        let up = [self.active, self.second.filter(|_| self.split)];
        let mut slots = up.into_iter().flatten().filter_map(|id| self.slot(id));
        slots.any(|slot| slot.tracker.asking())
    }

    /// The part of each session's window that is up in which something is
    /// typed or asked: all of it while Claude asks something there,
    /// otherwise the line the cursor is on, all across.
    fn typed_or_asked(&self) -> Vec<Patch> {
        let up = [self.active, self.second.filter(|_| self.split)];
        let slots = up.into_iter().flatten().filter_map(|id| self.slot(id));
        slots
            .filter_map(|slot| {
                let window = self.tile_params(slot, self.shown_pose(slot)?, true);
                let (center, half) = (window.center.truncate(), window.size / 2.0);
                let (from, to) = (center - half, center + half);
                let grid = slot.session.grid();
                if slot.tracker.asking() {
                    // (All that can be written in, not its empty border.)
                    let pad = Vec2::splat(grid.pad as f32);
                    return Some(Patch {
                        from: (from + pad).into(),
                        to: (to - pad).into(),
                    });
                }
                let (_, row) = slot.session.ime_cell()?;
                let high = grid.cell_h as f32;
                let top = from.y + (grid.pad + grid.top) as f32 + f32::from(row) * high;
                Some(Patch {
                    from: (from.x, top),
                    to: (to.x, top + high),
                })
            })
            .collect()
    }

    /// Whether those who call pass over a tile: the previews and the windows,
    /// their titles, what marks them as a whole, and the pet, which is drawn
    /// after them (see `pet_apart`). Everything else there is in the window is
    /// there to be clicked, or read there and then, and is in front of them:
    /// so whatever is added to the window is too, unless it is named here.
    fn callers_pass_over(&self, tile: &TileGpu) -> bool {
        let same = |other: &TileGpu| std::ptr::eq(tile, other);
        let label = |label: &Option<Label>| label.as_ref().is_some_and(|label| same(&label.tile));
        let found = self.find.as_ref().and_then(|find| find.marks.as_ref());
        self.slots.iter().any(|slot| {
            let own = [&slot.tile, &slot.pane_tile, &slot.mark];
            own.into_iter().any(same) || label(&slot.label) || label(&slot.pane_label)
        }) || found.is_some_and(|(_, tile)| same(tile))
            || self.scroll.fades.iter().any(same)
            || same(&self.scroll.bar)
            || self.pet.as_ref().is_some_and(|view| same(&view.sprite))
    }

    /// Whatever is in front of those who call, given the tiles this frame
    /// draws in the window: what is typed or asked, and all there is to be
    /// clicked, or read there and then, on whole pixels. Nothing while nobody
    /// is there nor about to be.
    pub(super) fn in_front_of_callers(&self, tiles: &[(&TileGpu, TileParams)]) -> Vec<Patch> {
        let calls = &self.calls;
        let wanted = calls.asked || calls.callers.wants_stage() || !calls.figures.is_empty();
        if !wanted || self.callers_grounded() {
            return Vec::new();
        }
        let round = ROUND * self.scale;
        let buttons = tiles
            .iter()
            .filter(|(tile, _)| !self.callers_pass_over(tile))
            .filter_map(|(_, params)| taken(self.viewport, params))
            .filter(|(_, seen)| *seen > HARDLY_SEEN)
            .map(|(patch, _)| Patch {
                from: (patch.from.0 - round, patch.from.1 - round),
                to: (patch.to.0 + round, patch.to.1 + round),
            });
        let typed = self.typed_or_asked();
        buttons.chain(typed).map(Patch::whole).collect()
    }

    /// The window as those who call find it, given the tiles this frame
    /// draws in it and what of that is in front of them: only while it is
    /// wanted.
    pub(super) fn callers_stage(
        &self,
        tiles: &[(&TileGpu, TileParams)],
        front: &[Patch],
    ) -> Option<Stage> {
        let calls = &self.calls;
        let wanted = calls.asked || calls.callers.wants_stage();
        if !wanted || self.callers_grounded() {
            return None;
        }
        let l = &self.layout;
        let pixel = callers::pixel(self.scale);
        let across = |params: &TileParams| {
            let half = params.size.x / 2.0;
            (params.center.x - half, params.center.x + half)
        };
        let mut kept: Vec<(f32, f32)> = [PROMPTS_TAG, DICTATE_TAG, CHANGES_TAG]
            .into_iter()
            .filter_map(|tag| self.tag_params(tag))
            .map(|(_, params)| across(&params))
            .collect();
        kept.extend(self.planter_across());
        kept.extend(self.presents_at_the_bottom().into_iter().flatten());
        let button = self.new_button_params();
        if button.center.y + button.size.y / 2.0 > self.viewport.1 as f32 - 30.0 * pixel {
            kept.push(across(&button));
        }
        // The edges, and what is over them.
        let around = self.perch_survey(tiles, &self.gift.look);
        let ground = &around.ground;
        let over: Vec<santa::present::Block> = (ground.taken.iter())
            .chain(&ground.lain_on)
            .chain(&around.passing)
            .copied()
            .collect();
        let ends = EDGE_ENDS * self.scale;
        let edges = ground
            .ledges
            .iter()
            .filter(|ledge| matches!(ledge.home, santa::present::Home::Window(_)))
            .map(|ledge| {
                let top = ledge.y - OVER_AN_EDGE * pixel;
                let there = over
                    .iter()
                    .filter(|block| block.from.1 < ledge.y - 0.5 && block.to.1 > top)
                    .map(|block| (block.from.0, block.to.0));
                Edge {
                    y: ledge.y,
                    clear: left_over((ledge.from + ends, ledge.to - ends), there),
                }
            })
            .collect();
        Some(Stage {
            viewport: (self.viewport.0 as f32, self.viewport.1 as f32),
            scale: self.scale,
            under: l
                .centers
                .iter()
                .map(|(_, y)| y + l.tile.1 / 2.0)
                .fold(0.0, f32::max),
            kept,
            edges,
            pet: self.pet_stands(),
            asking: self.asks_something(),
            typed: self.typed_or_asked().iter().map(part).collect(),
            front: front.iter().map(part).collect(),
            day: self.valentine().map_or(0, |(_, day)| day),
            skin: self.options.config.pet.then(|| self.pet_skin()),
        })
    }

    /// Keep what the frame just drawn found, for the next to go by.
    pub(super) fn callers_saw(&mut self, stage: Option<Stage>, front: Vec<Patch>) {
        (self.calls.stage, self.calls.front) = (stage, front);
        self.calls.asked = false;
    }

    /// The window's tiles with the pet's own taken out, to be drawn after those
    /// who call, while somebody does: it is clicked too, and its shape is no
    /// patch that could be cut out of them.
    pub(super) fn pet_apart<'a>(
        &self,
        tiles: Vec<(&'a TileGpu, TileParams)>,
    ) -> [Vec<(&'a TileGpu, TileParams)>; 2] {
        let pet = self.pet.as_ref().map(|view| &view.sprite);
        let Some(pet) = pet.filter(|_| !self.calls.figures.is_empty()) else {
            return [tiles, Vec::new()];
        };
        let (own, rest) = (tiles.into_iter()).partition(|(tile, _)| std::ptr::eq(*tile, pet));
        [rest, own]
    }

    /// The figures of the visit under way, to draw over the windows, each
    /// clear of the first so many of the frame's cuts; and those cuts: of what
    /// is in front of them, as much as any of them meets.
    pub(super) fn caller_tiles(
        &self,
        front: &[Patch],
    ) -> (Vec<(&TileGpu, TileParams)>, Vec<[f32; 4]>) {
        let calls = &self.calls;
        if calls.figures.is_empty() || self.callers_grounded() {
            return Default::default();
        }
        let pixel = callers::pixel(self.scale);
        let met = |patch: &&Patch| {
            let mut figures = calls.figures.iter();
            figures.any(|figure| {
                let (from, to) = figure.bounds(pixel);
                from.0 < patch.to.0
                    && patch.from.0 < to.0
                    && from.1 < patch.to.1
                    && patch.from.1 < to.1
            })
        };
        let front: Vec<&Patch> = front.iter().filter(met).collect();
        let mut alike: Vec<(Shape, usize, bool)> = Vec::new();
        let tiles = calls.figures.iter().filter_map(|figure| {
            let of = (figure.shape, figure.frame, figure.mirrored);
            let nth = alike.iter().filter(|other| **other == of).count();
            alike.push(of);
            let picture = calls.pictures.iter().find(|p| p.of == of && p.nth == nth)?;
            let (from, to) = figure.bounds(pixel);
            let (from, to) = (Vec2::from(from), Vec2::from(to));
            let params = TileParams {
                opacity: figure.seen,
                cuts: front.len(),
                clip: (figure.down_to.is_some() || figure.up_from.is_some()).then(|| {
                    (
                        figure.up_from.unwrap_or(f32::MIN),
                        figure.down_to.unwrap_or(f32::MAX),
                    )
                }),
                ..TileParams::plain(((from + to) / 2.0).extend(0.0), to - from)
            };
            Some((&picture.tile, params))
        });
        let tiles = tiles.collect();
        let cuts = front
            .iter()
            .map(|patch| [patch.from.0, patch.from.1, patch.to.0, patch.to.1])
            .collect();
        (tiles, cuts)
    }

    /// Whether the pet is out, playing Cupid.
    pub(super) fn pet_flies(&self) -> bool {
        self.calls.pet_flies
    }

    /// The window is hidden: a visit under way is over.
    pub(super) fn callers_unseen(&mut self) {
        self.calls.pet_flies = false;
        self.calls.callers.clear();
        self.calls.figures.clear();
        self.calls.pictures.clear();
        self.calls.stage = None;
    }

    /// For tests: have the next frame look the window over for them.
    pub fn survey_for_callers(&mut self) {
        self.calls.asked = true;
    }

    /// For tests. `KIND[:SEED]` sends one out now (`cupid`, `balloon`, `pigeon`,
    /// `lovebirds`, `hedgehogs`, `swans` or `bee`; seed 1 if none is given),
    /// `at:FRACTION` keeps it that far through its visit, for a picture,
    /// `burst` bursts the balloon that is there, and `off` sends whoever is
    /// there away. `due:KIND[:SEED]` has one fall due, so that it comes when
    /// it is its turn; `pause:SECONDS` has the pause that runs end that many
    /// seconds from now; and `clock` has them come by the clock from now
    /// on, as in the app. Whatever cannot be done says so.
    pub fn caller_command(&mut self, command: &str) -> Result<()> {
        let usage = || {
            anyhow::anyhow!(
                "caller:cupid|balloon|pigeon|lovebirds|hedgehogs|swans|bee[:SEED]|at:FRACTION|burst|off|due:KIND[:SEED]|pause:SECONDS|clock"
            )
        };
        let now = Instant::now();
        let parts: Vec<&str> = command.split(':').collect();
        let seeded = |rest: &[&str]| -> Result<u64> {
            match rest {
                [] => Ok(1),
                [seed] => seed.parse().map_err(|_| usage()),
                _ => Err(usage()),
            }
        };
        if self.callers_grounded() && parts != ["off"] {
            anyhow::bail!(
                "caller:{command}: nobody can call: {} (they come from 1 to 15 February, HEXCODE_MONTH=2 in a development build, with Valentine's theme on, to a window that can be seen)",
                self.describe_valentine()
            );
        }
        let calls = &mut self.calls;
        let stage = calls.stage.clone().unwrap_or_default();
        match parts[..] {
            ["off"] => {
                calls.callers.clear();
                calls.queue.clear();
            }
            ["clock"] => calls.callers.come_by_clock(),
            ["burst"] => {
                if !calls.callers.burst() {
                    anyhow::bail!("caller:burst: there is no balloon");
                }
            }
            ["at", along] => {
                let along = drift::held_at(along)?;
                if calls.callers.call().is_none() {
                    anyhow::bail!("caller:{command}: nobody is there to be kept");
                }
                calls.callers.pin(along, &stage);
            }
            ["pause", secs] => {
                let secs: f64 = secs.parse().map_err(|_| usage())?;
                calls.queue.rest(now, secs);
            }
            ["due", who, ref rest @ ..] => {
                let who = Caller::named(who).ok_or_else(usage)?;
                calls.callers.have_due(who, seeded(rest)?);
            }
            [who, ref rest @ ..] => {
                let who = Caller::named(who).ok_or_else(usage)?;
                if !calls.callers.send(who, seeded(rest)?, &stage) {
                    anyhow::bail!("caller:{command}: there is no room for it in this window");
                }
                calls.pictures.clear();
                calls.spoken = false;
            }
            [] => return Err(usage()),
        }
        Ok(())
    }

    /// Who is there, who waits and who comes next, in two lines, for
    /// diagnostics.
    pub(super) fn describe_callers(&self) -> [String; 2] {
        if self.callers_grounded() {
            return ["callers: none can come", "callers' turns: none"].map(str::to_owned);
        }
        let calls = &self.calls;
        let stage = calls.stage.clone().unwrap_or_default();
        let there = (calls.callers.call())
            .map_or("nobody is there".to_owned(), |call| call.describe(&stage));
        let day = self.valentine().map_or(0, |(_, day)| day);
        let next = match calls.callers.next_due(self.season.clock(), day) {
            Some((secs, who)) => format!("{} in {secs:.0}s", who.name()),
            None => "nobody, by no clock".to_owned(),
        };
        [
            format!("callers: {there}; next: {next}"),
            format!("callers' {}", calls.queue.describe(Instant::now())),
        ]
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        config::Config,
        popout::Win,
        season::{Season, Today},
        valentine::Look,
        workspace::dictating::tests::{Alone, workspace},
    };

    /// A window of the app's own on a day of Valentine's, drawn a frame at a
    /// time.
    pub(in crate::workspace) struct Dressed {
        pub(in crate::workspace) w: Alone,
        view: wgpu::TextureView,
        _texture: wgpu::Texture,
    }

    impl Dressed {
        pub(in crate::workspace) fn new(day: u32, look: Look) -> Option<Dressed> {
            let mut w = workspace()?;
            w.season.keep(Some(Today {
                season: Season::Valentines,
                day,
            }));
            w.options.config.valentine_look = look;
            w.set_viewport((2600, 1600), 2.0, 56.0).unwrap();
            let (texture, view) = crate::headless::offscreen_target(&w.gpu, w.viewport);
            let mut dressed = Dressed {
                w,
                view,
                _texture: texture,
            };
            // (Its session has printed nothing yet, or has: either way its
            // window is up after a frame or two.)
            for _ in 0..100 {
                dressed.frame();
                if dressed
                    .w
                    .slots
                    .iter()
                    .all(|slot| slot.surface.has_content())
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            dressed.settle();
            Some(dressed)
        }

        pub(in crate::workspace) fn frame(&mut self) {
            self.w.pump();
            self.w.render(&self.view).unwrap();
        }

        /// Frames until the window is where it goes.
        pub(in crate::workspace) fn settle(&mut self) {
            for slot in &mut self.w.slots {
                slot.snap();
            }
            self.frame();
            self.frame();
        }

        pub(in crate::workspace) fn resize(&mut self, size: (u32, u32), scale: f32) {
            self.w.set_viewport(size, scale, 28.0 * scale).unwrap();
            let (texture, view) = crate::headless::offscreen_target(&self.w.gpu, size);
            (self._texture, self.view) = (texture, view);
            self.settle();
        }

        pub(in crate::workspace) fn window(&self) -> Patch {
            let slot = self.w.slot(self.w.active.unwrap()).unwrap();
            let params = self
                .w
                .tile_params(slot, self.w.shown_pose(slot).unwrap(), true);
            taken(self.w.viewport, &params).unwrap().0
        }

        pub(in crate::workspace) fn sends(&mut self, who: &str) {
            self.w.survey_for_callers();
            self.frame();
            self.w.caller_command(who).unwrap();
            self.frame();
        }
    }

    fn meet(a: &Patch, b: &Patch) -> bool {
        a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
    }

    #[test]
    fn what_stands_and_climbs_is_never_over_a_window_a_tag_or_a_button() {
        for look in Look::ALL {
            let Some(mut d) = Dressed::new(14, look) else {
                return;
            };
            for (size, scale) in [((2600, 1600), 2.0), ((900, 500), 1.0), ((1800, 1100), 2.0)] {
                d.w.set_viewport(size, scale, 28.0 * scale).unwrap();
                let (texture, view) = crate::headless::offscreen_target(&d.w.gpu, size);
                (d._texture, d.view) = (texture, view);
                d.settle();
                let standing = d.w.standing_for_valentines(&[]);
                assert!(
                    !standing.is_empty(),
                    "{look:?} {size:?} {:?}",
                    d.w.planter_strip()
                );
                let window = d.window();
                let tags = (0..d.w.tags.len()).filter_map(|tag| d.w.tag_params(tag));
                let kept: Vec<Patch> = tags
                    .map(|(_, params)| params)
                    .chain([d.w.new_button_params()])
                    .filter_map(|params| taken(size, &params))
                    .map(|(patch, _)| patch)
                    .collect();
                assert!(kept.len() > 2);
                // (With the tags themselves drawn it all stands as well.)
                let drawn: Vec<_> = (0..d.w.tags.len())
                    .filter_map(|tag| d.w.tag_params(tag))
                    .map(|(tag, params)| (&tag.tile, params))
                    .collect();
                assert_eq!(d.w.standing_for_valentines(&drawn).len(), standing.len());
                for (_, params) in &standing {
                    let (patch, _) = taken(size, params).unwrap();
                    assert!(!meet(&patch, &window), "{look:?} {size:?}: {patch:?}");
                    for tag in &kept {
                        assert!(!meet(&patch, tag), "{look:?} {size:?}: {patch:?} {tag:?}");
                    }
                }
                // And a frame with something of the window in the place of
                // one of them goes without that one, and only that.
                let (_, first) = standing[0];
                let over = TileParams::plain(first.center, first.size * 0.5);
                let tile = &d.w.new_button;
                let left = d.w.standing_for_valentines(&[(tile, over)]).len();
                assert_eq!(left, standing.len() - 1);
            }
        }
    }

    #[test]
    fn what_is_typed_and_all_there_is_to_click_is_in_front_of_whoever_calls() {
        let Some(mut d) = Dressed::new(9, Look::Hearts) else {
            return;
        };
        // (Petals in the air as well: they have cuts of their own.)
        d.w.valentine_command("seen:36").unwrap();
        d.sends("hedgehogs");
        // (Where they pass a tag.)
        let passes = (1..20).find(|step| {
            let along = format!("at:{}", f64::from(*step) / 20.0);
            d.w.caller_command(&along).unwrap();
            d.frame();
            d.frame();
            !d.w.caller_tiles(&d.w.calls.front).1.is_empty()
        });
        assert!(passes.is_some());
        let front = d.w.calls.front.clone();
        let (figures, cuts) = d.w.caller_tiles(&front);
        assert!(!figures.is_empty());
        for (_, params) in &figures {
            assert_eq!(params.cuts, cuts.len());
        }
        // (Of what is in front, as much as they meet.)
        assert!(!cuts.is_empty() && cuts.len() < front.len(), "{cuts:?}");
        // All the tags there are, the button under the stack and the line
        // with the cursor, whole.
        let within = |patch: Patch| {
            front.iter().any(|cut| {
                cut.from.0 <= patch.from.0
                    && cut.from.1 <= patch.from.1
                    && cut.to.0 >= patch.to.0
                    && cut.to.1 >= patch.to.1
            })
        };
        let tags = (0..d.w.tags.len()).filter_map(|tag| d.w.tag_params(tag));
        let clicked = tags
            .map(|(_, params)| params)
            .chain([d.w.new_button_params()]);
        for params in clicked {
            assert!(within(taken(d.w.viewport, &params).unwrap().0));
        }
        let window = d.window();
        let typed = d.w.typed_or_asked();
        assert_eq!(typed.len(), 1);
        assert!(within(typed[0]));
        let grid = d.w.slots[0].session.grid();
        assert!((typed[0].to.1 - typed[0].from.1 - grid.cell_h as f32).abs() < 0.01);
        assert_eq!(
            (typed[0].from.0, typed[0].to.0),
            (window.from.0, window.to.0)
        );
        // The petals are cut at the same, and at labels of their own after
        // those: none is cut by fewer.
        let before = cuts.len();
        let label = TileParams::plain(Vec3::new(200.0, 700.0, 0.0), Vec2::new(380.0, 1000.0));
        let labels: Vec<_> = (0..14)
            .map(|row| TileParams {
                center: Vec3::new(200.0, 120.0 + 110.0 * row as f32, 0.0),
                size: Vec2::new(380.0, 40.0),
                ..label
            })
            .map(|params| (&d.w.new_button, params))
            .collect();
        let (petals, all) = d.w.petals_behind(&labels, cuts.clone());
        assert!(!petals.is_empty());
        assert_eq!(all[..before], cuts[..]);
        for (_, params) in &petals {
            assert!(params.cuts == 0 || params.cuts > before);
            assert!(params.cuts <= all.len());
        }
        assert!(petals.iter().any(|(_, params)| params.cuts > 0));
    }

    /// A window's name, and what is done to it to have it so.
    type Scene = (&'static str, fn(&mut Dressed));

    /// The windows in which everything there is to click or read is looked for.
    const SCENES: [Scene; 9] = [
        ("as it is", |_| {}),
        ("two side by side", |d| {
            d.w.toggle_split();
        }),
        ("the find bar", |d| d.w.find_in(Win::Main, "round")),
        ("a dictation", |d| {
            d.w.dictate_step(Win::Main, "start").unwrap();
            d.w.dictate_step(Win::Main, "hear:round it once, at the end")
                .unwrap();
        }),
        ("typing held back", |d| {
            let billed = crate::billing::Report {
                auth: Some(crate::billing::Auth::Key),
                subscribed_before: true,
                ..Default::default()
            };
            let id = d.w.active.unwrap();
            let slot = d.w.slots.iter_mut().find(|slot| slot.session.id == id);
            slot.unwrap().ledger.take(billed);
        }),
        ("a preview pointed at", |d| {
            let at = d.w.stack[0];
            let slot = d.w.slot(at).unwrap();
            let pose = slot.motion.pose();
            d.w.mouse_move(pose.x, pose.y);
        }),
        ("the pet speaks", |d| {
            d.w.pet_command("say:Hello.").unwrap();
        }),
        ("a low window", |d| d.resize((1000, 520), 1.0)),
        ("a stack that scrolls", |d| {
            d.resize((2000, 1000), 2.0);
            d.w.mouse_move(300.0, 600.0);
        }),
    ];

    /// What there is to click at a point or to read there and then, if there is
    /// anything but a window or a preview.
    fn there(d: &Dressed, at: Vec2) -> Option<Hover> {
        let hover = d.w.hover_at(at);
        let passed = matches!(hover, Hover::None | Hover::Pane(_) | Hover::Stack(_));
        (!passed || d.w.opened_at(at)).then_some(hover)
    }

    #[test]
    fn everything_there_is_to_click_or_to_read_is_in_front_of_whoever_calls() {
        let mut met: Vec<std::mem::Discriminant<Hover>> = Vec::new();
        for (scene, stage) in SCENES {
            let Some(mut d) = Dressed::new(9, Look::Hearts) else {
                return;
            };
            d.w.options.config.pet = true;
            d.w.window_focused = true;
            // Sessions in three folders, each with its heading.
            let folder = std::env::temp_dir();
            let own = ["storefront", "billing-api", "ios-app"].map(|name| {
                let dir = folder.join(format!("hexcode-callers-{}-{name}", std::process::id()));
                std::fs::create_dir_all(&dir).unwrap();
                dir
            });
            let cat = |dir: &std::path::PathBuf| Launch::Command {
                argv: vec!["/bin/cat".to_owned(), "-".to_owned()],
                cwd: Some(dir.clone()),
            };
            d.w.start(own.iter().map(cat).collect(), false).unwrap();
            for _ in 0..200 {
                d.frame();
                if d.w.slots.iter().all(|slot| slot.surface.has_content()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            d.settle();
            stage(&mut d);
            d.settle();
            for dir in own {
                std::fs::remove_dir(dir).ok();
            }
            for who in Caller::ALL {
                d.sends(who.name());
                d.w.caller_command("at:0.45").unwrap();
                d.settle();
                let pixel = callers::pixel(d.w.scale);
                let step = (5.0 * d.w.scale) as usize;
                let (width, height) = d.w.viewport;
                let (mouse, front) = (d.w.mouse, d.w.calls.front.clone());
                let figure = d.w.calls.figures[0];
                let ((x, y), (to_x, to_y)) = figure.bounds(pixel);
                let half = ((to_x - x) / 2.0, (to_y - y) / 2.0);
                let mut found = 0;
                for (x, y) in (0..height as usize)
                    .step_by(step)
                    .flat_map(|y| (0..width as usize).step_by(step).map(move |x| (x, y)))
                {
                    let at = Vec2::new(x as f32, y as f32);
                    let Some(hover) = there(&d, at) else { continue };
                    found += 1;
                    met.push(std::mem::discriminant(&hover));
                    // Whoever is right over it takes no click there.
                    d.w.calls.figures = vec![Figure {
                        at: (at.x - half.0, at.y - half.1),
                        down_to: None,
                        up_from: None,
                        ..figure
                    }];
                    d.w.mouse = at;
                    assert!(
                        !d.w.over_a_caller(),
                        "{scene}: {who:?} takes {hover:?} at {at}"
                    );
                    // And is not drawn there: but for the pet, which is drawn
                    // after them, and the little room round a button that is its
                    // own as well.
                    let roomy = matches!(
                        hover,
                        Hover::Pet | Hover::HeadingStar(_) | Hover::HeadingAdd(_)
                    );
                    let (tiles, cuts) = d.w.caller_tiles(&front);
                    let cut = |[left, top, right, foot]: &[f32; 4]| {
                        (*left..*right).contains(&at.x) && (*top..*foot).contains(&at.y)
                    };
                    assert!(
                        roomy || cuts.iter().any(cut),
                        "{scene}: {who:?} is over {hover:?} at {at}"
                    );
                    assert!(tiles.iter().all(|(_, params)| params.cuts == cuts.len()));
                    d.w.mouse = mouse;
                }
                assert!(found > 40, "{scene}: {found}");
                // Each heading's button itself is.
                for index in 0..d.w.headings.len() {
                    let buttons = [
                        d.w.heading_star_params(index, false),
                        d.w.heading_add_params(index, false),
                    ];
                    for params in buttons.into_iter().flatten() {
                        let middle = (params.center.x, params.center.y);
                        let in_sight = d.w.in_stack_view(middle.1);
                        let cut = |patch: &Patch| meets((patch.from, patch.to), middle);
                        assert!(!in_sight || front.iter().any(cut), "{scene}: {index}");
                    }
                }
                d.w.calls.figures = vec![figure];
                // The pet is drawn after them, and once.
                let mut tiles = Vec::new();
                d.w.add_pet(&mut tiles);
                let pets = tiles.len();
                let [rest, own] = d.w.pet_apart(tiles);
                assert_eq!((rest.len(), own.len()), (0, pets), "{scene}");
                d.w.caller_command("off").unwrap();
            }
        }
        // All there is was met with somewhere.
        for hover in [
            Hover::Tag(0),
            Hover::NewButton,
            Hover::Heading(0),
            Hover::HeadingStar(0),
            Hover::HeadingAdd(0),
            Hover::Pet,
            Hover::PetBubble,
            Hover::StackClose(0),
            Hover::StackPop(0),
            Hover::Find(search::Part::Field),
            Hover::Guard(0),
            Hover::GuardButton(0),
        ] {
            let kind = std::mem::discriminant(&hover);
            assert!(met.contains(&kind), "no {hover:?} in any scene");
        }
    }

    #[test]
    fn between_two_showers_of_petals_no_frame_is_asked_for_them() {
        for look in Look::ALL {
            let Some(mut d) = Dressed::new(9, look) else {
                return;
            };
            let sky = d.w.sky();
            let next = |d: &mut Dressed, seen: f64| {
                d.w.valentine_command(&format!("seen:{seen}")).unwrap();
                let now = Instant::now();
                let next = d.w.tend_valentine(now);
                next.map(|at| at.saturating_duration_since(now).as_secs_f64())
            };
            // (The first shower is some thirty seconds in, and the next minutes
            // later.)
            assert!(crate::valentine::petals::falling(1, look, 36.0, sky).len() > 1);
            assert!(
                next(&mut d, 36.0).is_some_and(|next| next < 0.2),
                "{look:?}"
            );
            for seen in [120.0, 150.0, 200.0] {
                let wait = next(&mut d, seen);
                assert!(d.w.dressing.falling.is_empty(), "{look:?} {seen}");
                // (Of the paper hearts one or another glows by turns.)
                let least = match look {
                    Look::Hearts => 0.3,
                    Look::Roses => 5.0,
                };
                assert!(
                    wait.is_none_or(|wait| wait >= least),
                    "{look:?} {seen}: {wait:?}"
                );
            }
        }
    }

    #[test]
    fn a_look_chosen_in_the_settings_is_there_at_the_next_frame() {
        let Some(mut d) = Dressed::new(14, Look::Hearts) else {
            return;
        };
        let has = |d: &Dressed| {
            let line = d.w.describe_valentine();
            (
                line.contains("paper hearts"),
                line.contains("climbing roses"),
            )
        };
        assert_eq!(has(&d), (true, false));
        let costume = |d: &Dressed| d.w.pet_costume().map(|costume| costume.look);
        assert_eq!(costume(&d), Some(Look::Hearts));
        assert!(d.w.planter_across().is_some());
        d.w.options.config.valentine_look = Look::Roses;
        d.frame();
        assert_eq!(has(&d), (false, true));
        assert_eq!(costume(&d), Some(Look::Roses));
        assert!(d.w.planter_across().is_none());
        assert_eq!(d.w.standing_for_valentines(&[]).len(), 4);
        // Put away, all of it is gone, the pet's too and the Dock icon's.
        assert_eq!(d.w.dock_dress(), crate::dock::Dress::Arrow);
        d.w.options.config.valentine = false;
        d.frame();
        assert_eq!(costume(&d), None);
        assert!(d.w.standing_for_valentines(&[]).is_empty());
        assert!(d.w.hung_for_valentines(&[]).is_empty());
        assert_eq!(d.w.dock_dress(), crate::dock::Dress::Plain);
        d.w.options.config.valentine = true;
        d.w.options.config.dock_arrow = false;
        d.frame();
        assert_eq!(d.w.dock_dress(), crate::dock::Dress::Plain);
        assert_eq!(costume(&d), Some(Look::Roses));
    }

    #[test]
    fn out_of_the_season_put_away_or_not_seen_nothing_is_there_and_nothing_asked_for() {
        let Some(mut d) = Dressed::new(9, Look::Roses) else {
            return;
        };
        let now = Instant::now;
        d.sends("balloon");
        assert!(d.w.calls.callers.call().is_some());
        assert!(d.w.tend_valentine(now()).is_some());
        // Not seen: whoever was there is gone.
        d.w.set_window_visible(false);
        assert!(d.w.tend_valentine(now()).is_none());
        assert_eq!(d.w.tend_callers(now()), santa::Next::Nothing);
        assert!(d.w.calls.callers.call().is_none() && d.w.calls.pictures.is_empty());
        assert!(d.w.caller_command("bee").is_err());
        d.w.set_window_visible(true);
        d.sends("balloon");
        // Put away.
        d.w.options.config.valentine = false;
        assert!(d.w.tend_valentine(now()).is_none());
        assert_eq!(d.w.tend_callers(now()), santa::Next::Nothing);
        assert!(d.w.calls.callers.call().is_none());
        d.w.options.config.valentine = true;
        // Any other day of the year, the winter's among them.
        let winter = Today {
            season: Season::Winter,
            day: 1,
        };
        for today in [None, Some(winter)] {
            d.w.season.keep(Some(Today {
                season: Season::Valentines,
                day: 15,
            }));
            d.frame();
            assert!(d.w.tend_valentine(now()).is_some());
            d.w.season.keep(today);
            assert!(d.w.tend_valentine(now()).is_none());
            assert_eq!(d.w.tend_callers(now()), santa::Next::Nothing);
            assert!(d.w.caller_command("bee").is_err());
            assert!(d.w.valentine_command("seen:1").is_err());
            assert_eq!(d.w.pet_costume(), None);
            assert!(d.w.hung_for_valentines(&[]).is_empty());
            assert!(d.w.standing_for_valentines(&[]).is_empty());
        }
    }

    /// In how many of the usual layouts each that goes along the bottom can
    /// come, beside the winter's: windows from 500 to 1400 points high,
    /// three sizes of text, one window up or two, and a Claude Code session
    /// in each: a rule, a prompt of one, two or four lines with the cursor in
    /// its last or its first, a rule, and no status line, one or two. (`cargo
    /// test usual_layouts -- --nocapture` prints them.)
    #[test]
    fn in_all_the_usual_layouts_those_along_the_bottom_can_come() {
        let Some(mut d) = Dressed::new(9, Look::Hearts) else {
            return;
        };
        let cat = || Launch::Command {
            argv: vec!["/bin/cat".to_owned(), "-".to_owned()],
            cwd: Some(std::env::temp_dir()),
        };
        d.w.start(vec![cat()], false).unwrap();
        let who = [Caller::Hedgehogs, Caller::Swans, Caller::Pigeon];
        let (mut layouts, mut winters) = (0, 0);
        let (mut boxes, mut windows) = (0, 0);
        let mut can = [0; 3];
        let (mut lower, mut behind) = ([0; 3], [0; 3]);
        for size in [11.0, 13.0, 16.0] {
            d.w.options.config = Config {
                font_size: Some(size),
                ..d.w.options.config.clone()
            };
            let fonts = d.w.options.font().load(2.0).unwrap();
            d.w.new_fonts(fonts);
            for split in [false, true] {
                if d.w.split != split {
                    d.w.toggle_split();
                }
                for high in (500..=1400).step_by(50) {
                    d.w.set_viewport((2600, high * 2), 2.0, 56.0).unwrap();
                    d.w.apply_layout(true);
                    d.settle();
                    d.w.survey_for_callers();
                    let front = d.w.in_front_of_callers(&[]);
                    let mut stage = d.w.callers_stage(&[], &front).unwrap();
                    assert_eq!(stage.typed.len(), 1 + usize::from(split));
                    let strip = d.w.planter_strip().place();
                    boxes += usize::from(strip.is_some());
                    windows += 1;
                    winters += 9 * 2 * usize::from(d.w.runner_band().pixel().is_some());
                    let grid = d.w.slot(d.w.active.unwrap()).unwrap().session.grid();
                    let top = d.window().from.1 + (grid.pad + grid.top) as f32;
                    for (status, prompt) in [0, 1, 2]
                        .into_iter()
                        .flat_map(|s| [1, 2, 4].map(|p| (s, p)))
                    {
                        for cursor in [1, prompt] {
                            layouts += 1;
                            let row = f32::from(grid.rows) - (status + 1 + cursor) as f32;
                            let line = top + row * grid.cell_h as f32;
                            for part in &mut stage.typed {
                                (part.0.1, part.1.1) = (line, line + grid.cell_h as f32);
                            }
                            for (at, who) in who.into_iter().enumerate() {
                                if let Some((down, edge)) = callers::along_the_bottom(who, &stage) {
                                    can[at] += 1;
                                    lower[at] += usize::from(down > 0.0 && !edge);
                                    behind[at] += usize::from(edge);
                                }
                            }
                        }
                    }
                }
            }
        }
        println!("the flower box stands in {boxes} windows of {windows}");
        println!("of {layouts} layouts the penguins and the reindeer can come in {winters}");
        for (at, who) in who.into_iter().enumerate() {
            println!(
                "{}: in {} (lower in {}, behind the window's edge in {})",
                who.name(),
                can[at],
                lower[at],
                behind[at]
            );
        }
        assert_eq!(can, [layouts; 3]);
        assert_eq!(winters, layouts);
        assert_eq!(boxes, windows);
    }

    #[test]
    fn what_is_left_of_a_stretch_is_what_nothing_else_has() {
        let left = |others: &[(f32, f32)]| left_over((10.0, 100.0), others.iter().copied());
        assert_eq!(left(&[]), [(10.0, 100.0)]);
        assert_eq!(left(&[(40.0, 50.0)]), [(10.0, 40.0), (50.0, 100.0)]);
        // In any order, over one another, and past the ends.
        assert_eq!(
            left(&[(60.0, 70.0), (0.0, 20.0), (65.0, 80.0), (90.0, 200.0)]),
            [(20.0, 60.0), (80.0, 90.0)]
        );
        assert_eq!(left(&[(0.0, 200.0)]), []);
        assert_eq!(left(&[(200.0, 300.0)]), [(10.0, 100.0)]);
    }
}
