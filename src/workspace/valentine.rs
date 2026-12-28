//! What Valentine's dresses the window up with (see `crate::valentine`), as
//! the window keeps and draws it: the string of paper hearts and the flower
//! box, or the climbing rose and the petals that lie along the bottom; the
//! petals that drift; and what the pet and the Dock icon wear.
//!
//! What hangs along the top is behind all there is in the window, and hung
//! where nothing else is, as the winter's lights are: a span near
//! something that fades in fades out with it. What stands or climbs is
//! over the windows' shadows and keeps to where no window is: the strip
//! under them, and the margins at the sides. A frame in which anything of
//! the window is in its place is drawn without it. Nothing of it is in any
//! hit test.
//!
//! Every picture is made for the day, once, and again only when the day,
//! the look or the size of the window has changed; a span of hearts also
//! when one of its hearts lights up or goes out. Frames are asked for only
//! while petals drift, when a heart changes, and for the next spell of
//! petals. Out of the season, with the theme off or the window not seen
//! nothing is done and nothing asked for.

use std::cell::RefCell;

use super::{sky::flake_tiles, strand::taken, *};
use crate::{
    lights,
    pet::Costume,
    season::{Season, Today},
    snow::{Flake, Patch},
    valentine::{Canvas, Look, petals, planter, strand, vine},
};

/// What the petals and the hearts go by: the same every time.
const SEED: u64 = 0x5e1f_0214_b0d1_ca2d;
/// How much more than it asked to be looked at the petals' clock goes on by
/// at the most, in seconds: after a stall (the Mac slept) none is suddenly
/// elsewhere.
const STALL: f64 = 0.5;
/// How far from the top of the window, under the title bar, the vines down
/// the sides begin, in points; and how much of their width there must be
/// room for, in their own pixels.
const SIDES_FROM: f32 = 2.0;
const SIDES_LEAST: f32 = 9.0;
/// How large a pixel of the petals that lie along the bottom is, in points.
const LYING_POINTS: f32 = 2.0;

/// A picture as it is drawn: what it is of, its tile, and how large it is
/// in its own pixels.
struct Picture<K> {
    of: K,
    tile: TileGpu,
    size: (usize, usize),
    /// (Kept for as long as the tile draws from it.)
    pixels: wgpu::Texture,
}

impl<K: PartialEq> Picture<K> {
    fn new(scene: &Scene, gpu: &Gpu, of: K, size: (usize, usize), rgba: &[u8]) -> Self {
        let (tile, pixels) = scene.create_pixels(gpu, size.0 as u32, size.1 as u32);
        Scene::write_pixels(gpu, &pixels, rgba);
        Self {
            of,
            tile,
            size,
            pixels,
        }
    }

    fn of_canvas(scene: &Scene, gpu: &Gpu, of: K, canvas: &Canvas) -> Self {
        let size = (canvas.width, canvas.height);
        Self::new(scene, gpu, of, size, &canvas.rgba())
    }

    /// Where it is drawn: its top-left corner there, each of its pixels so
    /// large.
    fn at(&self, from: (f32, f32), pixel: f32) -> TileParams {
        let size = Vec2::new(self.size.0 as f32, self.size.1 as f32) * pixel;
        let center = Vec2::new(from.0, from.1) + size / 2.0;
        TileParams::plain(center.extend(0.0), size)
    }
}

/// Have one be the picture of `of`, made if it is not: returns whether it
/// was.
fn keep<K: PartialEq>(
    kept: &mut Option<Picture<K>>,
    of: K,
    make: impl FnOnce(K) -> Picture<K>,
) -> bool {
    if kept.as_ref().is_some_and(|picture| picture.of == of) {
        return false;
    }
    *kept = Some(make(of));
    true
}

/// What the last frame drew, for diagnostics.
#[derive(Clone, Debug, Default, PartialEq)]
struct Drawn {
    /// Of what hangs along the top; none, if nobody has looked yet.
    spans: Option<usize>,
    sides: usize,
    planter: Option<(f32, f32)>,
    lying: usize,
    petals: usize,
}

/// The dressing, as the window keeps it.
#[derive(Default)]
pub(super) struct Dressing {
    /// How long the window has been seen dressed up, in seconds, and when
    /// it last was looked at; and how soon it then asked to be again.
    seen: f64,
    last: Option<Instant>,
    asked: f64,
    /// How long of that the petals have drifted, and whether they hang where they are since
    /// it was last looked at: to save power.
    drifted: f64,
    hang: bool,
    /// The petals in the air, and their pictures by kind.
    pub(super) falling: Vec<Flake>,
    petals: Vec<TileGpu>,
    /// The string's spans, from the window's left edge on, each of two
    /// that come in turn and with its hearts as bright as that.
    string: Vec<Picture<(usize, [u8; strand::HEARTS])>>,
    /// The hearts a test has said are aglow.
    aglow: Option<Vec<usize>>,
    /// The vine along the top: which spans, on which day, and a picture of
    /// each; and those down the sides, how long and on which day.
    vine: Option<(std::ops::Range<usize>, u32)>,
    spans: Vec<Picture<()>>,
    sides: [Option<Picture<(usize, u32)>>; 2],
    planter: Option<Picture<(u32, usize)>>,
    /// The petals along the bottom, stretch by stretch.
    lying: Vec<Picture<(usize, u32)>>,
    /// Whether the Dock icon has its arrow.
    arrow: bool,
    /// How many pictures have been made, for diagnostics.
    made: usize,
    drawn: RefCell<Drawn>,
}

impl Dressing {
    /// Let its time pass, while the window is seen: returns how long that
    /// is by now. From now on the petals drift, or `hang`.
    fn pass(&mut self, now: Instant, hang: bool) -> f64 {
        let hung = std::mem::replace(&mut self.hang, hang);
        if let Some(last) = self.last.replace(now) {
            let since = now.saturating_duration_since(last).as_secs_f64();
            let since = since.min(self.asked + STALL);
            self.seen += since;
            self.drifted += if hung { 0.0 } else { since };
        }
        self.seen
    }
}

/// How the window is dressed up, and on which day of the season: none out
/// of it, or with the theme put away.
fn dressed(today: Option<Today>, wanted: bool, look: Look) -> Option<(Look, u32)> {
    let today = today.filter(|today| today.season == Season::Valentines && wanted)?;
    Some((look, today.day))
}

/// Whether anything this frame draws in the window is in a part of it.
fn in_the_way(there: &[(Patch, f32)], from: (f32, f32), to: (f32, f32)) -> bool {
    there.iter().any(|(patch, _)| {
        patch.from.0 < to.0 && patch.to.0 > from.0 && patch.from.1 < to.1 && patch.to.1 > from.1
    })
}

impl Workspace {
    /// How the window is dressed up now, and on which day of the season.
    pub(super) fn valentine(&self) -> Option<(Look, u32)> {
        let config = &self.options.config;
        dressed(self.season.today(), config.valentine, config.valentine_look)
    }

    /// What the pet wears for it.
    pub(super) fn pet_costume(&self) -> Option<Costume> {
        self.valentine().map(|(look, day)| Costume { look, day })
    }

    /// What the Dock icon is to look like, as the last frame found.
    pub fn dock_dress(&self) -> crate::dock::Dress {
        match self.dock_hat() {
            true => crate::dock::Dress::Hat,
            false if self.dressing.arrow => crate::dock::Dress::Arrow,
            false => crate::dock::Dress::Plain,
        }
    }

    /// How large a pixel of what hangs and climbs is: as the lights'.
    fn hanging_pixel(&self) -> f32 {
        lights::pixel(self.scale) as f32
    }

    /// The vines down the sides: where each begins, and how many of its
    /// pixels long there is room for it to be. None where there is not the
    /// room beside the windows.
    fn side_places(&self) -> [Option<((f32, f32), usize)>; 2] {
        let l = &self.layout;
        let pixel = self.hanging_pixel();
        let top = (self.top_inset + SIDES_FROM * self.scale).round();
        let long = ((self.viewport.1 as f32 - top) / pixel).max(0.0) as usize;
        let edge = (l.centers[1].0 + l.tile.0 / 2.0).ceil();
        let room = [l.preview_left, self.viewport.0 as f32 - edge];
        std::array::from_fn(|side| {
            let fits = long > 0 && room[side] >= SIDES_LEAST * pixel;
            fits.then_some(([(0.0, top), (edge, top)][side], long))
        })
    }

    /// The strip under the sessions' windows, as the flower box finds it.
    pub(super) fn planter_strip(&self) -> planter::Strip {
        let l = &self.layout;
        let half = (l.tile.0 / 2.0, l.tile.1 / 2.0);
        let tags = [PROMPTS_TAG, DICTATE_TAG, CHANGES_TAG];
        let taken = tags
            .into_iter()
            .filter_map(|tag| self.tag_params(tag))
            .map(|(_, p)| (p.center.x - p.size.x / 2.0, p.center.x + p.size.x / 2.0));
        planter::Strip {
            viewport: self.viewport,
            scale: self.scale,
            under: l
                .centers
                .iter()
                .map(|(_, y)| y + half.1)
                .fold(0.0, f32::max),
            from: (l.preview_left + l.preview_w)
                .max(l.stack_w)
                .max(l.centers[0].0 - half.0),
            to: l.centers[1].0 + half.0,
            taken: taken.collect(),
        }
    }

    /// From where to where across the flower box stands, if the last frame
    /// drew it.
    pub(super) fn planter_across(&self) -> Option<(f32, f32)> {
        let (left, _) = self.dressing.drawn.borrow().planter?;
        let wide = planter::WIDTH as f32 * self.planter_strip().pixel() as f32;
        Some((left, left + wide))
    }

    /// Which spans the vine along the top has: from the first that is clear
    /// of the window's own buttons to the last clear of the usage readout,
    /// whatever else comes and goes there.
    fn vine_spans(&self) -> std::ops::Range<usize> {
        let mut there: Vec<(Patch, f32)> = Vec::new();
        there.extend(self.window_buttons());
        there.extend(
            self.usage_params()
                .and_then(|(_, params)| taken(self.viewport, &params))
                .map(|(patch, _)| (patch, 1.0)),
        );
        let route = self.hang(&there, vine::HANGS);
        let (first, last) = (route.stretches.first(), route.stretches.last());
        first
            .zip(last)
            .map_or(0..0, |(first, last)| first.start..last.end)
    }

    /// The window's own buttons, which the system draws.
    fn window_buttons(&self) -> Option<(Patch, f32)> {
        (self.top_inset > 0.0).then(|| {
            let to = (WINDOW_BUTTONS.x * self.scale, WINDOW_BUTTONS.y * self.scale);
            let from = (0.0, 0.0);
            (Patch { from, to }, 1.0)
        })
    }

    /// Where something so many rows high hangs, with that there.
    fn hang(&self, there: &[(Patch, f32)], rows: usize) -> lights::Route {
        let width = self.viewport.0 as f32;
        lights::clear(width, self.scale, self.top_inset, there, rows)
    }

    /// Let the dressing's time pass, and have every picture of it ready for
    /// this frame. Returns when the window is to be drawn next for it.
    pub(super) fn tend_valentine(&mut self, now: Instant) -> Option<Instant> {
        let on = self.valentine();
        self.dressing.arrow = on.is_some() && self.options.config.dock_arrow;
        let Some((look, day)) = on else {
            if self.dressing.last.is_some() || !self.dressing.petals.is_empty() {
                self.dressing = Dressing::default();
            }
            return None;
        };
        if !self.window_visible {
            // (Its time stands still, and the petals with it.)
            self.dressing.last = None;
            return None;
        }
        let sky = self.sky();
        let sides = self.side_places();
        let place = self.planter_strip().place();
        let rows = place.map_or(planter::HEIGHT, |(_, rows)| rows);
        let spans = match look {
            Look::Hearts => 0..lights::spans_across(sky.width, sky.scale),
            Look::Roses => self.vine_spans(),
        };
        let (scene, gpu, dressing) = (&self.scene, &self.gpu, &mut self.dressing);
        let seen = dressing.pass(now, self.low_power);
        dressing.falling = petals::falling(SEED, look, dressing.drifted, sky);
        if dressing.petals.is_empty() {
            dressing.petals = (0..petals::kinds())
                .map(|kind| petals::picture(kind).rgba())
                .map(|rgba| {
                    let size = petals::SIZE as u32;
                    let (tile, pixels) = scene.create_pixels(gpu, size, size);
                    Scene::write_pixels(gpu, &pixels, &rgba);
                    tile
                })
                .collect();
        }
        let at = (seen * 1000.0) as u64;
        match look {
            Look::Hearts => {
                (dressing.vine, dressing.sides) = (None, [None, None]);
                dressing.spans.clear();
                dressing.lying.clear();
                dressing.string.truncate(spans.end);
                for span in spans {
                    let mut levels = strand::levels(SEED, at, span);
                    if let Some(told) = &dressing.aglow {
                        levels = std::array::from_fn(|heart| {
                            let this = span * strand::HEARTS + heart;
                            if told.contains(&this) {
                                strand::LEVELS
                            } else {
                                0
                            }
                        });
                    }
                    let of = (span % 2, levels);
                    match dressing.string.get_mut(span) {
                        Some(picture) if picture.of == of => {}
                        Some(picture) => {
                            let (.., rgba) = strand::picture(span, levels);
                            Scene::write_pixels(gpu, &picture.pixels, &rgba);
                            picture.of = of;
                            dressing.made += 1;
                        }
                        None => {
                            let (wide, high, rgba) = strand::picture(span, levels);
                            let picture = Picture::new(scene, gpu, of, (wide, high), &rgba);
                            dressing.string.push(picture);
                            dressing.made += 1;
                        }
                    }
                }
                let made = keep(&mut dressing.planter, (day, rows), |(day, rows)| {
                    let canvas = planter::picture(day, rows);
                    Picture::of_canvas(scene, gpu, (day, rows), &canvas)
                });
                dressing.made += usize::from(made);
            }
            Look::Roses => {
                dressing.string.clear();
                dressing.planter = None;
                if dressing.vine != Some((spans.clone(), day)) {
                    let top = vine::Top {
                        spans: spans.len(),
                        day,
                    };
                    let pictures = top.pictures();
                    dressing.spans = pictures
                        .iter()
                        .map(|picture| Picture::of_canvas(scene, gpu, (), picture))
                        .collect();
                    dressing.made += pictures.len();
                    dressing.vine = Some((spans, day));
                }
                for (at, side) in [vine::Side::Left, vine::Side::Right]
                    .into_iter()
                    .enumerate()
                {
                    let Some((_, long)) = sides[at] else {
                        dressing.sides[at] = None;
                        continue;
                    };
                    let made = keep(&mut dressing.sides[at], (long, day), |(long, day)| {
                        let canvas = vine::side(side, long, day);
                        Picture::of_canvas(scene, gpu, (long, day), &canvas)
                    });
                    dressing.made += usize::from(made);
                }
                let wide = petals::LYING_WIDE as f32 * LYING_POINTS * sky.scale;
                let stretches = (sky.width / wide).ceil().max(1.0) as usize;
                if dressing
                    .lying
                    .first()
                    .is_some_and(|first| first.of.1 != day)
                {
                    dressing.lying.clear();
                }
                while dressing.lying.len() < stretches {
                    let stretch = dressing.lying.len();
                    let canvas = petals::lying(SEED, stretch, day);
                    let picture = Picture::of_canvas(scene, gpu, (stretch, day), &canvas);
                    dressing.lying.push(picture);
                    dressing.made += 1;
                }
            }
        }
        // The petals, unless they hang; and a heart that changes, if there are
        // any (the last frame drew the string, or this is the first for a while)
        // and no petals draw it often enough.
        let mut wait = match dressing.hang {
            true => f64::INFINITY,
            false => petals::next(dressing.drifted, sky),
        };
        if look == Look::Hearts
            && (dressing.hang || dressing.falling.is_empty())
            && dressing.drawn.borrow().spans != Some(0)
            && dressing.aglow.is_none()
        {
            wait = wait.min((strand::next_change(at) - at) as f64 / 1000.0);
        }
        dressing.asked = if wait.is_finite() { wait } else { 0.0 };
        wait.is_finite()
            .then(|| now + Duration::from_secs_f64(wait))
    }

    /// The petals that drift, where the snow would be, and the labels they
    /// are cut at, which come after the cuts there are already (`before`).
    pub(super) fn petals_behind<'a>(
        &'a self,
        tiles: &[(&'a TileGpu, TileParams)],
        mut before: Vec<[f32; 4]>,
    ) -> (Vec<(&'a TileGpu, TileParams)>, Vec<[f32; 4]>) {
        let dressing = &self.dressing;
        if dressing.falling.is_empty() || !self.window_visible {
            return (Vec::new(), before);
        }
        let front = self.in_front_of_the_snow(tiles);
        let room = crate::gpu::scene::CUTS - before.len().min(crate::gpu::scene::CUTS);
        let petals = (dressing.falling.iter())
            .filter_map(|petal| Some((*petal, petal.drawn(&front, room)?)));
        let (mut drawn, cuts) = flake_tiles(petals, &dressing.petals, &front);
        dressing.drawn.borrow_mut().petals = drawn.len();
        // (Cut at a label of theirs a petal is cut at all those before it
        // too: they are what is typed, asked and clicked, which it is
        // behind as well.)
        for (_, params) in drawn.iter_mut().filter(|(_, params)| params.cuts > 0) {
            params.cuts += before.len();
        }
        before.extend(cuts);
        (drawn, before)
    }

    /// What hangs along the top, to draw behind the tiles there are: each
    /// span of it that is clear of all of them, fading with one that fades
    /// near it.
    pub(super) fn hung_for_valentines<'a>(
        &'a self,
        tiles: &[(&'a TileGpu, TileParams)],
    ) -> Vec<(&'a TileGpu, TileParams)> {
        let dressing = &self.dressing;
        let (rows, margin) = match (&dressing.vine, dressing.string.is_empty()) {
            _ if !self.window_visible => return Vec::new(),
            (Some(_), _) => (vine::HANGS, vine::MARGIN),
            (None, false) => (strand::HIGH, strand::MARGIN),
            (None, true) => return Vec::new(),
        };
        let mut there: Vec<(Patch, f32)> = tiles
            .iter()
            .filter_map(|(_, p)| taken(self.viewport, p))
            .collect();
        there.extend(self.window_buttons());
        let route = self.hang(&there, rows);
        let pixel = route.pixel as f32;
        let at = |span: usize| (route.covers(span).from.0 - margin as f32 * pixel, 0.0);
        let mut out = Vec::new();
        for (span, seen) in route.spans().zip(&route.seen) {
            let params = match &dressing.vine {
                Some((spans, _)) if spans.contains(&span) => dressing
                    .spans
                    .get(span - spans.start)
                    .map(|picture| (&picture.tile, picture.at(at(span), pixel))),
                Some(_) => None,
                None => (dressing.string.get(span))
                    .map(|picture| (&picture.tile, picture.at(at(span), pixel))),
            };
            if let Some((tile, params)) = params {
                let opacity = *seen;
                out.push((tile, TileParams { opacity, ..params }));
            }
        }
        dressing.drawn.borrow_mut().spans = Some(out.len());
        out
    }

    /// What stands and climbs beside and under the windows, to draw over
    /// their shadows: whatever has nothing of the window in its place.
    pub(super) fn standing_for_valentines<'a>(
        &'a self,
        tiles: &[(&'a TileGpu, TileParams)],
    ) -> Vec<(&'a TileGpu, TileParams)> {
        let dressing = &self.dressing;
        // (The first of them a frame draws.)
        *dressing.drawn.borrow_mut() = Drawn::default();
        let on = !dressing.lying.is_empty() || dressing.planter.is_some();
        if !on || !self.window_visible {
            return Vec::new();
        }
        let there: Vec<(Patch, f32)> = tiles
            .iter()
            .filter_map(|(_, p)| taken(self.viewport, p))
            .collect();
        let mut drawn = dressing.drawn.borrow_mut();
        let mut out = Vec::new();
        let (width, height) = (self.viewport.0 as f32, self.viewport.1 as f32);
        let mut stand = |tile: &'a TileGpu, params: TileParams| {
            let half = params.size / 2.0;
            let center = params.center.truncate();
            let (from, to) = (center - half, (center + half).min(Vec2::new(width, height)));
            let clear = !in_the_way(&there, from.into(), to.into());
            if clear {
                out.push((tile, params));
            }
            clear
        };
        let pixel = self.hanging_pixel();
        for (picture, place) in dressing.sides.iter().zip(self.side_places()) {
            if let Some((picture, (from, _))) = picture.as_ref().zip(place)
                && stand(&picture.tile, picture.at(from, pixel))
            {
                drawn.sides += 1;
            }
        }
        let under_tags = [PROMPTS_TAG, DICTATE_TAG, CHANGES_TAG]
            .into_iter()
            .filter_map(|tag| self.tag_params(tag))
            .map(|(_, params)| params.center.y + params.size.y / 2.0)
            .fold(0.0, f32::max);
        let size = LYING_POINTS * self.scale;
        for (stretch, picture) in dressing.lying.iter().enumerate() {
            let left = stretch as f32 * petals::LYING_WIDE as f32 * size;
            // (In a low strip a little of them is under the bottom edge.)
            let top = (height - petals::LYING_HIGH as f32 * size).max(under_tags.ceil());
            if left < width && stand(&picture.tile, picture.at((left, top), size)) {
                drawn.lying += 1;
            }
        }
        if let Some(picture) = &dressing.planter {
            let strip = self.planter_strip();
            if let Some((place, _)) = strip.place()
                && stand(&picture.tile, picture.at(place, strip.pixel() as f32))
            {
                drawn.planter = Some(place);
            }
        }
        out
    }

    /// For tests: `seen:SECONDS` puts the dressing's clock there (the
    /// petals come in spells by it, and the hearts change), and
    /// `aglow:N,N` has those hearts be the ones aglow, by which they are
    /// from the window's left edge (four to a span), `aglow:auto` leaves
    /// them to the clock again. An error where the window is not dressed up.
    pub fn valentine_command(&mut self, command: &str) -> Result<()> {
        let usage = || anyhow::anyhow!("valentine:seen:SECONDS|aglow:N[,N...]|aglow:auto");
        let (order, rest) = command.split_once(':').ok_or_else(usage)?;
        if self.valentine().is_none() {
            anyhow::bail!(
                "valentine:{command}: {} (it is dressed up from 1 to 15 February, HEXCODE_MONTH=2 in a development build, with Valentine's theme on)",
                self.describe_valentine()
            );
        }
        match (order, rest) {
            ("seen", secs) => {
                let secs: f64 = secs.parse().map_err(|_| usage())?;
                if !(0.0..=1e7).contains(&secs) {
                    return Err(usage());
                }
                (self.dressing.seen, self.dressing.last) = (secs, None);
                self.dressing.drifted = secs;
            }
            ("aglow", "auto") => self.dressing.aglow = None,
            ("aglow", hearts) => {
                let hearts: std::result::Result<Vec<usize>, _> =
                    hearts.split(',').map(str::parse).collect();
                self.dressing.aglow = Some(hearts.map_err(|_| usage())?);
            }
            _ => return Err(usage()),
        }
        Ok(())
    }

    /// The dressing in a line, for diagnostics: as the last frame drew it,
    /// or why there is none.
    pub(super) fn describe_valentine(&self) -> String {
        let Some((look, day)) = self.valentine() else {
            let season = self.season.today().map(|today| today.season);
            return if season == Some(Season::Valentines) {
                "valentine: none: Valentine's theme is off".to_owned()
            } else {
                "valentine: none: it is not the season".to_owned()
            };
        };
        if !self.window_visible {
            return "valentine: none: the window cannot be seen".to_owned();
        }
        let dressing = &self.dressing;
        let drawn = dressing.drawn.borrow();
        let hung = match look {
            Look::Hearts => {
                let at = (dressing.seen * 1000.0) as u64;
                let hearts = dressing.string.len() * strand::HEARTS;
                let aglow: Vec<String> = match &dressing.aglow {
                    Some(told) => told.iter().map(usize::to_string).collect(),
                    None => (0..hearts)
                        .filter(|heart| strand::level(SEED, at, *heart) > 0)
                        .map(|heart| heart.to_string())
                        .collect(),
                };
                let stands = drawn.planter.map_or("no flower box".to_owned(), |(x, y)| {
                    format!("flower box at {:.0},{:.0}", x / self.scale, y / self.scale)
                });
                format!("aglow [{}]; {stands}", aglow.join(","))
            }
            Look::Roses => format!(
                "vines down {} sides; petals along {} stretches of the bottom",
                drawn.sides, drawn.lying
            ),
        };
        format!(
            "valentine: {}, day {day}: {} spans along the top; {hung}; {} petals in sight of {} in the air{}; seen for {:.1}s, looked at again in {:.1}s; {} pictures made",
            look.title(),
            drawn.spans.unwrap_or(0),
            drawn.petals,
            dressing.falling.len(),
            if dressing.hang { ", hanging" } else { "" },
            dressing.seen,
            dressing.asked,
            dressing.made
        )
    }

    /// Whether the Dock icon has its arrow, as the last frame found, or why
    /// it does not.
    pub(super) fn dock_arrow_line(&self) -> String {
        let config = &self.options.config;
        let why = match self.valentine() {
            _ if self.dressing.arrow => return "dock arrow: through the icon".to_owned(),
            None if config.valentine => "it is not the season",
            None => "Valentine's theme is off",
            Some(_) if !config.dock_arrow => "the arrow is off in the settings",
            Some(_) => "no frame has been drawn yet",
        };
        format!("dock arrow: none: {why}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_dressed_up_only_in_its_season_and_unless_put_away() {
        let day = |season, day| Some(Today { season, day });
        let (hearts, roses) = (Look::Hearts, Look::Roses);
        let valentines = day(Season::Valentines, 9);
        assert_eq!(dressed(valentines, true, hearts), Some((hearts, 9)));
        assert_eq!(dressed(valentines, true, roses), Some((roses, 9)));
        assert_eq!(dressed(valentines, false, roses), None);
        assert_eq!(dressed(day(Season::Winter, 9), true, hearts), None);
        assert_eq!(dressed(None, true, hearts), None);
    }

    #[test]
    fn its_clock_goes_only_while_it_is_looked_at_and_does_not_jump() {
        let start = Instant::now();
        let after = |secs: f64| start + Duration::from_secs_f64(secs);
        let mut dressing = Dressing::default();
        assert_eq!(dressing.pass(start, false), 0.0);
        // Asked to be looked at in ten seconds, and it was.
        dressing.asked = 10.0;
        assert!((dressing.pass(after(10.0), false) - 10.0).abs() < 1e-6);
        // Asked for a tick, and the Mac slept for an hour: no jump.
        dressing.asked = 0.1;
        assert!((dressing.pass(after(3610.0), false) - 10.6).abs() < 1e-6);
        // Not seen for a while: it goes on from where it was.
        dressing.last = None;
        assert!((dressing.pass(after(9000.0), false) - 10.6).abs() < 1e-6);
    }

    #[test]
    fn whatever_is_in_a_place_by_a_pixel_is_in_the_way() {
        let there = [(
            Patch {
                from: (100.0, 100.0),
                to: (200.0, 200.0),
            },
            0.1,
        )];
        assert!(in_the_way(&there, (150.0, 150.0), (160.0, 160.0)));
        assert!(in_the_way(&there, (0.0, 0.0), (101.0, 101.0)));
        assert!(!in_the_way(&there, (0.0, 0.0), (100.0, 100.0)));
        assert!(!in_the_way(&there, (200.0, 100.0), (300.0, 200.0)));
        assert!(!in_the_way(&[], (0.0, 0.0), (300.0, 300.0)));
    }

    use crate::workspace::dictating::tests::workspace;

    #[test]
    fn the_petals_hang_still_in_low_power_mode_and_drift_on_after_it() {
        for look in Look::ALL {
            let Some(mut w) = workspace() else { return };
            w.season.keep(Some(Today {
                season: Season::Valentines,
                day: 9,
            }));
            w.options.config.valentine = true;
            w.options.config.valentine_look = look;
            w.options.config.pet = false;
            w.set_viewport((1200, 800), 1.0, 28.0).unwrap();
            let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
            // In the middle of a spell.
            let start = Instant::now();
            let secs = (0..600)
                .map(f64::from)
                .find(|secs| petals::falling(SEED, look, *secs, w.sky()).len() > 5)
                .unwrap();
            w.valentine_command(&format!("seen:{secs}")).unwrap();
            w.render(&to).unwrap();
            let after = |ms: u64| start + Duration::from_millis(5000 + ms);
            w.dressing.last = None;
            // They drift, ten times a second.
            for tick in 0..10 {
                let next = w.tend_valentine(after(100 * tick)).unwrap();
                assert!(next <= after(100 * tick + 101), "{look:?}");
            }
            let there = w.dressing.falling.clone();
            assert!(there.len() > 5, "{look:?}");
            // The mode comes: they are where they were, however long it lasts, and
            // ask for nothing. The hearts go on, by a clock of their own.
            w.low_power = true;
            let mut now = after(900);
            let mut frames = 0;
            while now < after(600_000) {
                let next = w.tend_valentine(now);
                assert_eq!(w.dressing.falling, there, "{look:?}");
                assert_eq!(next.is_some(), look == Look::Hearts, "{look:?}");
                frames += 1;
                now = next
                    .unwrap_or(after(600_000))
                    .max(now + Duration::from_millis(1));
            }
            // (Three every nine seconds; none for the roses.)
            assert!(frames <= 220, "{look:?}: {frames}");
            // And on from there, with no jump for the time gone by.
            w.low_power = false;
            w.tend_valentine(after(700_000));
            assert_eq!(w.dressing.falling, there, "{look:?}");
            w.tend_valentine(after(700_500));
            assert_ne!(w.dressing.falling, there, "{look:?}");
            assert!(w.dressing.drifted < secs + 4.0, "{look:?}");
        }
    }

    /// Covered and seen again, or dressed up only then: with the petals still, nothing else
    /// has the window drawn for the hearts.
    #[test]
    fn the_paper_hearts_go_on_in_low_power_mode_whatever_came_before() {
        let Some(mut w) = workspace() else { return };
        w.season.keep(Some(Today {
            season: Season::Valentines,
            day: 9,
        }));
        w.options.config.valentine = true;
        w.options.config.valentine_look = Look::Hearts;
        w.options.config.pet = false;
        w.set_viewport((1200, 800), 1.0, 28.0).unwrap();
        let (_target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
        w.low_power = true;
        let soon = |w: &mut Workspace| {
            let now = Instant::now();
            let next = w.tend_valentine(now);
            next.is_some_and(|at| at < now + Duration::from_secs(10))
        };
        // The first frame there is.
        assert!(soon(&mut w));
        w.render(&to).unwrap();
        assert!(w.dressing.drawn.borrow().spans > Some(0) && soon(&mut w));
        // Covered, for nothing; and then again.
        w.set_window_visible(false);
        w.render(&to).unwrap();
        assert!(!soon(&mut w));
        w.set_window_visible(true);
        assert!(soon(&mut w));
        w.render(&to).unwrap();
        assert!(soon(&mut w));
        // With no room for the string nothing is asked for.
        w.set_viewport((1200, 800), 1.0, 0.0).unwrap();
        w.render(&to).unwrap();
        w.render(&to).unwrap();
        assert_eq!(w.dressing.drawn.borrow().spans, Some(0));
        assert!(!soon(&mut w));
    }
}
