//! What crosses the bottom of the window now and then (see `runners`), as
//! the window keeps and draws it: the visit under way, and a picture for
//! each frame of each figure in it, made once for the visit the first
//! time it is shown and kept until the visit is over. The figures stand on
//! the bank along the bottom as the last frame drew it (following it up
//! and down smoothly, see `runners::Glide`), in front of it, and are drawn
//! with the settled snow: over the windows' shadows, over the bottom of a
//! window or the tag that one taller than the strip under the windows
//! reaches up to, and under the presents that lie there (which they pass
//! behind, and do not stop at) and a panel that is open. Where the bank
//! is deeper than a figure may stand high, a little of its snow is drawn
//! again over the figure's feet, so that it wades in the bank and does
//! not float in front of it (see `snow::drift::lip`). Nothing here is
//! in any hit test: a click goes to whatever a figure is over.
//!
//! The snowball rolls on the bottom edge itself, in front of the bank and
//! through it, and the bank is bare behind it: its track (`runners::Track`)
//! is told to the bank as the plow's clearing is (see `runner_tracks`), and
//! stays, filling as the snow falls and drifts into it (`drift::refilled`),
//! when the snowball has gone.
//!
//! Nothing here asks for a frame but a visit under way, and that only
//! while something in it moves; between visits, one wake-up at the moment
//! the next is due. A track asks for none: the bank is drawn again as the
//! snow falls, and the track fills with it.

use std::cell::RefCell;

use super::*;
use crate::pet;
use crate::runners::{self, Cue, Figure, Glide, Kind, Shape};
use crate::snow::drift as fallen;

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
    /// Have the fox or the snowball come by the snow, the next due so many
    /// seconds of fall from now.
    SnowDue(Kind, f64),
}

/// Read a `runner:` step. Anything after what it takes is a mistake, and
/// said to be.
fn order(command: &str) -> Result<Order> {
    let usage = || {
        anyhow::anyhow!(
            "runner:reindeer|penguins|chase|carols|fox|snowball[:SEED]|at:FRACTION|off|due[:SECONDS]|due:fox|snowball[:SECONDS]"
        )
    };
    let mut parts = command.split(':');
    let first = parts.next().unwrap_or_default();
    let order = match first {
        "at" => Order::At(drift::held_at(parts.next().ok_or_else(usage)?)?),
        "off" => Order::Off,
        "due" if matches!(command.split(':').nth(1), Some("fox" | "snowball")) => {
            let kind = Kind::named(parts.next().unwrap_or_default()).ok_or_else(usage)?;
            let secs: f64 = parts.next().map(str::parse).transpose()?.unwrap_or(2.0);
            if !(0.0..=600.0).contains(&secs) {
                anyhow::bail!(
                    "runner:{command}: SECONDS is how long until it comes, in seconds of fall, from 0 to 600"
                );
            }
            Order::SnowDue(kind, secs)
        }
        "due" => {
            let secs: Option<f64> = parts.next().map(str::parse).transpose()?;
            // (Visits come minutes apart: further off than ten minutes,
            // and the one asked for would not be the next.)
            if secs.is_some_and(|secs| !(0.0..=600.0).contains(&secs)) {
                anyhow::bail!(
                    "runner:{command}: SECONDS is how long until the next comes, from 0 to 600"
                );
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

/// How deep a figure wades at the most where the bank is deeper than it
/// may stand high, in its pixels: a fifth of its height, which is to the
/// knee of the tall ones.
const WADES: usize = 4;

fn wades(high: usize) -> usize {
    (high / 5).clamp(1, WADES)
}

/// How many of its rows the picture of the snow before a figure is: as
/// deep as it wades, and for the fox as deep as it dives (see
/// `runners::dive`), a row more for the bank's lumps.
fn lip_rows(shape: Shape) -> usize {
    match shape {
        Shape::Fox => WADES.max(runners::SINKS + 1),
        _ => WADES,
    }
}

/// What a snowball asked for where too little snow lies is told, and the
/// fox where no storm's bank does. (The bank is as the last frame drew it:
/// after a step that moves the weather, a frame or two to draw it.)
const NO_SNOW: &str = "too little snow lies along the bottom for a snowball \
     (snow:at:3340 frames:100 has a layer)";
const NO_BANK: &str = "no storm's bank lies along the bottom for the fox \
     (snow:at:3836 frames:100 has one)";

/// Why one of a kind cannot come for want of snow, if it cannot: a
/// snowball where less than a proper layer lies, the fox where no storm's
/// bank does.
fn too_little(kind: Kind, band: &runners::Band) -> Option<&'static str> {
    let stage = runners::Stage {
        band: Some(*band),
        dog_free: true,
        christmas: true,
    };
    match kind {
        Kind::Snowball if !stage.free_for(kind) => Some(NO_SNOW),
        Kind::Fox if !stage.free_for(kind) => Some(NO_BANK),
        _ => None,
    }
}

/// The snow in front of a wading figure's feet: a picture as wide as the
/// figure, what is in it now, and where it is drawn this frame, if it is.
struct Wade {
    of: (Shape, usize),
    rows: usize,
    sprite: TileGpu,
    pixels: wgpu::Texture,
    drawn: Option<drift::Lip>,
    place: Option<(Vec2, Vec2)>,
}

/// How much snow lies in a snowball's track (see `drift::refilled`), as last
/// worked out: for which weather, step of the fall and track.
type TrackLies = ((u64, i64, u64), f64);

/// The visits, the pictures of the one under way, how high each of its
/// figures stands (by its shape and which of the visit's it is), the snow
/// in front of the feet of those that wade, how high the strip under the
/// windows was when they were last placed, how much snow lies in each
/// snowball's track, and how the fox is in the bank while it dives (as it
/// was when it went in, by where it went in: it stays so until it comes
/// out).
pub(super) struct Visitors {
    runners: runners::Runners,
    pictures: Vec<Picture>,
    glides: Vec<((Shape, usize), Glide)>,
    wades: Vec<Wade>,
    room: f32,
    track_lies: RefCell<Vec<TrackLies>>,
    dive: Option<(f32, runners::Dive)>,
    /// Whether a reindeer comes with a red nose and in its harness.
    harnessed: bool,
}

impl Visitors {
    pub(super) fn new(hourly: bool) -> Self {
        Self {
            runners: runners::Runners::new(runners::SEED, hourly),
            pictures: Vec::new(),
            glides: Vec::new(),
            wades: Vec::new(),
            room: 0.0,
            track_lies: RefCell::default(),
            dive: None,
            harnessed: true,
        }
    }

    /// Whether a reindeer would come in its harness, as the last frame had it.
    #[cfg(test)]
    pub(super) fn harnessed(&self) -> bool {
        self.harnessed
    }

    /// Whether a visit is under way.
    pub(super) fn busy(&self) -> bool {
        self.runners.busy()
    }

    /// Which kind is under way, if one is: it is on, for the queue.
    pub(super) fn under_way(&self) -> Option<Kind> {
        self.runners.under_way()
    }

    /// When the next fox or snowball falls due by the snow, in seconds of
    /// fall from now, and which, while it snows and they come by the clock
    /// and the snow.
    pub(super) fn snow_in(&self, snow: Option<(u64, f64)>) -> Option<(f64, &'static str)> {
        let (wait, kind) = self.runners.snow_in(snow?)?;
        Some((wait, kind.name()))
    }

    /// When the next falls due by the clock, in seconds from now, and
    /// which it is.
    pub(super) fn next_due(&self) -> Option<(f64, &'static str)> {
        let next = self.runners.next(santa::Wall::now());
        next.map(|(wait, kind)| (wait, kind.name()))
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
    /// penguin throws up is as high as its penguin, a note or the
    /// lantern's light goes by where its singer stands, and the reindeer's
    /// breath and what its hooves throw up by where it does.
    fn glide(&self, figure: &Figure) -> Option<Glide> {
        let of = figure.stands_with();
        self.glides
            .iter()
            .find(|(at, _)| *at == of)
            .map(|(_, glide)| *glide)
    }

    /// How a figure is in the bank, if it is the fox diving, or goes with
    /// it (the snow it threw up, the flakes in the air): while the fox is
    /// in the snow, all of it goes by how deep it went in.
    fn diving(&self, figure: &Figure, look: &runners::Look) -> Option<runners::Dive> {
        let fox = figure.stands_with().0 == Shape::Fox;
        let down = look.figures.iter().any(Figure::in_the_snow);
        self.dive.filter(|_| fox && down).map(|(_, dive)| dive)
    }

    /// A figure as it is drawn: the snow the fox threw up is the picture
    /// of it for how deep the bank is where it went in.
    fn dressed(&self, figure: &Figure) -> Figure {
        let mut dressed = *figure;
        if let (Shape::Plunge, Some((_, dive))) = (figure.shape, self.dive) {
            dressed.frame = dive.heap;
        }
        dressed
    }
}

impl Workspace {
    /// Why nothing may cross the bottom now, if nothing may: as for the
    /// sleigh, but a window too small for them is a matter for each visit.
    fn runners_grounded(&self) -> Option<santa::Grounded> {
        sleigh_grounded(
            self.in_winter(),
            self.options.config.snow,
            true,
            self.window_visible,
        )
    }

    /// The bottom of the window as a visit has it: the band under the
    /// sessions' windows (and under the button below the stack, where that
    /// is lower), and the tag under the focused window.
    pub(super) fn runner_band(&self) -> runners::Band {
        let l = &self.layout;
        let plus = self.new_button_params();
        let button = plus.center.y + plus.size.y / 2.0;
        let windows = l.centers.map(|(_, y)| y + l.tile.1 / 2.0);
        let lowest = windows.into_iter().fold(button, f32::max);
        // (The button, where those standing in the band would reach up
        // over it.)
        let reach = 2.0 * self.scale * runners::STANDING_REACH as f32;
        let button = (button > self.viewport.1 as f32 - reach).then(|| {
            let half = plus.size.x / 2.0;
            (plus.center.x - half, plus.center.x + half)
        });
        // (The tags under the window as one stretch: the one for the
        // prompts and the one for dictation after it.)
        let tag = [PROMPTS_TAG, DICTATE_TAG]
            .into_iter()
            .filter_map(|tag| self.tag_params(tag))
            .map(|(_, p)| {
                let half = p.size.x / 2.0;
                (p.center.x - half, p.center.x + half)
            })
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        runners::Band {
            viewport: self.viewport,
            room: self.viewport.1 as f32 - lowest,
            scale: self.scale,
            tag,
            // (And the tag for the changes, at the other end of the strip,
            // which has him beside it.)
            snowman: (self.snowman_block().map(|b| (b.from.0, b.to.0)))
                .into_iter()
                .chain(self.tag_params(CHANGES_TAG).map(|(_, p)| {
                    let half = p.size.x / 2.0;
                    (p.center.x - half, p.center.x + half)
                }))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))),
            button,
            presents: self.presents_at_the_bottom(),
            snow: self.snowfall(),
        }
    }

    /// The snow along the bottom as a visit has it, while it snows: enough
    /// lies for a snowball to pick up and for its track to show where on
    /// the whole a proper layer lies all the way along (`runners::LAYER`: a
    /// storm's snow, not an ordinary fall's line, and not a bottom the
    /// plow has just cleared); and the fox may dive where a storm's bank
    /// is deep (`deep::DEEP`). By the bank as the last frame drew it, or as
    /// it will be drawn where none has been drawn at this size yet.
    fn snowfall(&self) -> Option<runners::Snowfall> {
        let clock = self.snow.clock();
        fallen::falling(clock).then(|| {
            let lies = self.bank_depth() >= runners::LAYER;
            runners::Snowfall {
                seed: clock.seed(),
                fallen: clock.fallen(),
                lies,
                bare: self.bank_bare(runners::deep::DEEP),
            }
        })
    }

    /// Which weather it is and how far it has snowed, while it snows: what
    /// the fox's moment goes by.
    pub(super) fn runner_snow(&self) -> Option<(u64, f64)> {
        let clock = self.snow.clock();
        fallen::falling(clock).then(|| (clock.seed(), clock.fallen()))
    }

    /// Where the snowballs' tracks are, from where to where across the
    /// window in physical pixels, and how much snow lies in each (as
    /// `drift::refilled` says): what the bank along the bottom has there, if
    /// it is less than it would have. Nothing while it does not snow.
    pub(super) fn runner_tracks(&self) -> Vec<(f32, f32, f64)> {
        let clock = self.snow.clock();
        let tracks = self.runners.runners.tracks();
        if tracks.is_empty() || !fallen::falling(clock) {
            return Vec::new();
        }
        let snow = runners::Snowfall {
            seed: clock.seed(),
            fallen: clock.fallen(),
            lies: true,
            bare: [None; runners::BARE],
        };
        let step = (clock.fallen() / fallen::STEP).floor() as i64;
        let width = self.viewport.0 as f32;
        let mut kept = self.runners.track_lies.borrow_mut();
        let mut found = Vec::new();
        for track in tracks
            .iter()
            .filter(|track| snow.shows(track) && track.to > track.from)
        {
            let of = (clock.seed(), step, track.moment.to_bits());
            let lies = match kept.iter().find(|(at, _)| *at == of) {
                Some((_, lies)) => *lies,
                None => {
                    let lies = fallen::refilled(clock, track.moment);
                    kept.push((of, lies));
                    lies
                }
            };
            found.push((track.from * width, track.to * width, lies));
        }
        // (Only what is asked for now is kept.)
        kept.retain(|((seed, at, _), _)| *seed == clock.seed() && *at == step);
        found
    }

    /// Whether the pet is the dog and is out after the gingerbread man, or
    /// either of them is out playing Cupid: then its place is empty.
    pub(super) fn pet_out(&self) -> bool {
        self.pet_flies() || self.pet_skin() == pet::Skin::Shepherd && self.runners.runners.dog_out()
    }

    /// Whether the dog may go out after the gingerbread man: he is not the
    /// pet, or he is and is awake. (A chase due while he sleeps is missed.)
    fn dog_free(&self) -> bool {
        self.pet_skin() != pet::Skin::Shepherd
            || !self.options.config.pet
            || self.pet.as_ref().is_none_or(|view| !view.life.sleeping())
    }

    /// The window as the visits are told of it, with what there is along the
    /// bottom if that is `wanted`.
    pub(super) fn runner_stage(&self, wanted: bool) -> runners::Stage {
        runners::Stage {
            band: wanted.then(|| self.runner_band()),
            dog_free: self.dog_free(),
            christmas: self.in_christmas(),
        }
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
        // The plow drives through whatever is on its way: a visit it meets
        // is over. (They take turns, so only a test's step brings the two
        // together.)
        if self.settling.plowing() {
            self.runners.runners.off(now);
        }
        // (The window is only looked over for a visit when there is one
        // under way, waiting or due: the snow draws many frames between
        // visits.)
        let snow = self.runner_snow();
        let wanted = grounded.is_none() && self.runners.runners.wanted(wall, snow);
        let stage = self.runner_stage(wanted);
        // (One that is here goes as it came.)
        if !self.runners.runners.busy() {
            self.runners.harnessed = stage.christmas;
        }
        let turns = &mut self.turns.turns;
        let (next, cues) = self
            .runners
            .runners
            .tend_in_turn(now, wall, grounded, &stage, turns);
        let room = stage.band.map(|band| band.room);
        if let Some(room) = room {
            self.runners.room = room;
        }
        let skin = self.pet_skin();
        if let Some(view) = &mut self.pet {
            for cue in cues {
                match (cue, skin) {
                    (Cue::Reindeer, _) => {
                        view.life.remark(pet::When::Reindeer, "look");
                    }
                    // It dances a little to the singing, and says so.
                    (Cue::Carols, _) => {
                        view.life.remark(pet::When::Carols, "dance");
                    }
                    (Cue::Fox, _) => {
                        view.life.remark(pet::When::Fox, "look");
                    }
                    (Cue::Snowball, _) => {
                        view.life.remark(pet::When::Snowball, "look");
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
            self.runners.wades.clear();
            self.runners.dive = None;
            return next;
        };
        let p = look.pixel as f32;
        let mut glides = Vec::new();
        for wade in &mut self.runners.wades {
            wade.place = None;
        }
        // The fox goes into the bank as deep as it is where it lands, as
        // it is when it goes in: how deep is kept until it comes out, or
        // another fox goes in somewhere else.
        let landed = look
            .figures
            .iter()
            .find(|figure| figure.shape == Shape::Plunge)
            .map(|figure| figure.x);
        if self.runners.dive.is_some_and(|(at, _)| Some(at) != landed) {
            self.runners.dive = None;
        }
        for figure in &look.figures {
            let figure = &self.runners.dressed(figure);
            let (width, height) = figure.shape.size();
            if figure.shape.afoot() {
                let wide = width as f32 * p;
                // (The snowball rolls on the bottom edge, through the
                // snow: it stands on none, and wades in none.)
                let snow = if figure.shape.rolls() {
                    0.0
                } else {
                    self.bank_under(figure.x, figure.x + wide) / p
                };
                let most = runners::highest(room, figure.shape.stands_as(), look.pixel);
                let x = figure.x / p;
                let glide = match self.runners.glide(figure) {
                    Some(glide) => glide.on(snow, most, x, figure.shape),
                    None => Glide::new(snow, most, x),
                };
                glides.push(((figure.shape, figure.id), glide));
                // Where it stands lower than the snow is deep, the snow
                // before its feet: a picture of its own, made again when
                // the figure has gone on a pixel. (The fox in the snow is
                // in the bank up to its hind legs: the bank's snow is
                // before all of it that went in.)
                let mut stands = glide.lift.max(0.0) as usize;
                let mut deep = wades(height);
                if figure.in_the_snow() {
                    let dive = match self.runners.dive {
                        Some((_, dive)) => dive,
                        None => runners::dive(snow),
                    };
                    self.runners.dive = landed.map(|at| (at, dive));
                    (stands, deep) = (dive.lift, dive.into + 1);
                }
                let lip = (!figure.shape.rolls())
                    .then(|| self.bank_lip(figure.x, width, stands, deep))
                    .flatten();
                if let Some(lip) = lip {
                    let of = (figure.shape, figure.id);
                    let rows = lip_rows(figure.shape);
                    let at = match self.runners.wades.iter().position(|wade| wade.of == of) {
                        Some(at) => at,
                        None => {
                            let (sprite, pixels) =
                                self.scene
                                    .create_pixels(&self.gpu, width as u32, rows as u32);
                            self.runners.wades.push(Wade {
                                of,
                                rows,
                                sprite,
                                pixels,
                                drawn: None,
                                place: None,
                            });
                            self.runners.wades.len() - 1
                        }
                    };
                    let wade = &mut self.runners.wades[at];
                    let size = Vec2::new(width as f32, wade.rows as f32) * p;
                    // (On the bank's own rows: counted from the whole
                    // pixel the snow in it was taken from, not from
                    // where the figure is between two as it glides.)
                    let foot = self.viewport.1 as f32 - stands as f32 * p;
                    wade.place = Some((Vec2::new(lip.first as f32 * p, foot - size.y), size));
                    let rows = wade.rows;
                    if wade.drawn.as_ref() != Some(&lip)
                        && let Some(rgba) = self.lip_picture(&lip, rows)
                    {
                        let wade = &mut self.runners.wades[at];
                        Scene::write_pixels(&self.gpu, &wade.pixels, &rgba);
                        wade.drawn = Some(lip);
                    }
                }
            }
            if self.runners.picture(figure).is_some() {
                continue;
            }
            let (sprite, pixels) = self
                .scene
                .create_pixels(&self.gpu, width as u32, height as u32);
            let rgba = match self.runners.harnessed {
                true => runners::picture(figure.shape, figure.frame, figure.mirrored),
                false => runners::unharnessed(figure.shape, figure.frame, figure.mirrored),
            };
            Scene::write_pixels(&self.gpu, &pixels, &rgba);
            self.runners.pictures.push(Picture {
                of: Visitors::pictured(figure),
                sprite,
                _pixels: pixels,
            });
        }
        // (A note still in the air when its singer has walked out of sight
        // stays as high as he stood, and does not drop to the bottom.)
        for figure in look.figures.iter().filter(|figure| !figure.shape.afoot()) {
            let of = figure.stands_with();
            if glides.iter().all(|(at, _)| *at != of)
                && let Some(glide) = self.runners.glide(figure)
            {
                glides.push((of, glide));
            }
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
        for figure in &look.figures {
            let figure = self.runners.dressed(figure);
            let (wide, high) = figure.shape.size();
            let size = Vec2::new(wide as f32, high as f32) * pixel;
            let lift = self.runners.glide(&figure).map_or(0.0, |glide| glide.lift);
            // The fox in the snow is as deep in the bank as it went in,
            // and what it threw up lies on the bank over it. (Its tail and
            // hind legs may reach up over the strip under the windows for
            // that second or two: it is never made smaller to fit.)
            if let Some(dive) = self.runners.diving(&figure, &look) {
                let rise = if figure.shape == Shape::Plunge {
                    dive.into
                } else {
                    0
                };
                let top = self.viewport.1 as f32 - (dive.lift + rise) as f32 * pixel - size.y;
                places.push((figure, Vec2::new(figure.x, top), size));
                continue;
            }
            // One that leaps rises no higher than it may stand: it is not
            // to cover what is over the strip under the windows.
            let rise = if figure.shape.afoot() {
                let high = figure.shape.stands_as();
                let most = runners::highest(self.runners.room, high, look.pixel);
                figure.rise.min((most - lift).max(0.0))
            } else {
                figure.rise
            };
            // The snow a penguin throws up is only where it slides on snow.
            // (By where it stands, which changes seldom, and not by the
            // snow under the spray: on patchy snow that came and went.)
            if figure.shape == Shape::Spray && lift < 1.0 {
                continue;
            }
            // (And what the reindeer's hooves throw up is only where some
            // lies: by the snow itself, since the reindeer often stands on
            // the bottom edge however much there is.)
            if figure.shape == Shape::Kick && self.bank_under(figure.x, figure.x + size.x) < pixel {
                continue;
            }
            let top = self.viewport.1 as f32 - (lift + rise) * pixel - size.y;
            places.push((figure, Vec2::new(figure.x, top), size));
        }
        places
    }

    /// The figures of the visit under way, to draw with the settled snow,
    /// in front of it and of whatever they reach up over: the bottom of a
    /// window, the tag under it. (A present that lies there is drawn over
    /// them, and so is a panel that is open.) They are there only for a few seconds. After each that
    /// wades comes the snow before its feet, a tile of its own: nothing
    /// is in the frame twice for it. (A note that fades shows less.)
    pub(super) fn runner_tiles(&self, now: Instant) -> Vec<(&TileGpu, TileParams)> {
        if !self.runners.busy() {
            return Vec::new();
        }
        let plain = |at: Vec2, size: Vec2| TileParams::plain((at + size / 2.0).extend(0.0), size);
        self.runner_places(now)
            .into_iter()
            .filter_map(|(figure, at, size)| {
                let picture = self.runners.picture(&figure)?;
                let shown = TileParams {
                    opacity: figure.shows,
                    ..plain(at, size)
                };
                let wade = (self.runners.wades.iter())
                    .find(|wade| wade.of == (figure.shape, figure.id))
                    .and_then(|wade| Some((&wade.sprite, wade.place?)))
                    .map(|(sprite, (at, size))| (sprite, plain(at, size)));
                Some(std::iter::once((&picture.sprite, shown)).chain(wade))
            })
            .flatten()
            .collect()
    }

    /// For tests: `reindeer`, `penguins`, `chase`, `carols`, `fox` or
    /// `snowball` sets one out now
    /// (`:SEED` after it gives which way it goes and the rest of what a
    /// seed gives), `at:FRACTION` keeps the one under way that far through
    /// for a picture (0 is when it sets out, 1 when it is over), and `off`
    /// puts it away. `due` says when the next is due by the clock, and
    /// `due:SECONDS` has them come by the clock from now on, as in the
    /// app, the next that many seconds from now; `due:fox[:SECONDS]` (or
    /// `due:snowball`) has them come by the clock and the snow, and puts
    /// the snow that many seconds of fall (2 if not said) short of the next
    /// fox's moment (or snowball's).
    /// Where nothing can come (it is not the season, the snow is off, the
    /// window cannot be seen, there is no room under the windows, a
    /// snowball where too little snow lies, the fox where no storm's bank
    /// does) a visit asked for says so. Returns what there is to say.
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
                if let Some(secs) = secs {
                    self.runners.runners.due_in(wall, secs);
                }
                let line = match self.runners.runners.next(Some(wall)) {
                    Some((wait, kind)) => {
                        format!("runner: next is the {} in {wait:.0}s", kind.name())
                    }
                    None => "runner: none come by the clock (runner:due:SECONDS has them come)"
                        .to_owned(),
                };
                return Ok(Some(line));
            }
            Order::SnowDue(kind, secs) => {
                // (After a step that put the snow elsewhere, no frame has
                // let it fall yet: the weather is the clock's all the same.)
                if let Some(grounded) = self.runners_grounded() {
                    anyhow::bail!(
                        "runner:{command}: it does not snow here: {}",
                        grounded.why()
                    );
                }
                let clock = self.snow.clock();
                let weather = (clock.seed(), clock.fallen());
                let at = self
                    .runners
                    .runners
                    .snow_due_in(kind, weather, secs)
                    .ok_or_else(|| anyhow::anyhow!("runner:{command}: no storm to come has one"))?;
                self.snow.put(snow::Clock::at(weather.0, at));
                let line = self.runners.runners.describe_storm(Some((weather.0, at)));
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
        if let Some(why) = too_little(kind, &band) {
            anyhow::bail!("runner:{command}: {why}");
        }
        if !self.runners.runners.start(now, kind, seed, &band, None) {
            anyhow::bail!("runner:{command}: there is no room at all under the windows");
        }
        Ok(None)
    }

    /// For tests: one of a kind falls due now, by a seed, and sets out
    /// when it is its turn. Says why not, if none can come.
    pub(super) fn book_runner(
        &mut self,
        now: Instant,
        kind: Kind,
        seed: u64,
    ) -> std::result::Result<(), String> {
        if kind == Kind::Chase && !self.dog_free() {
            return Err("the dog is asleep in his place, and stays there".to_owned());
        }
        let band = self.runner_band();
        if let Some(why) = too_little(kind, &band) {
            return Err(why.to_owned());
        }
        let turns = &mut self.turns.turns;
        if !self.runners.runners.book(now, kind, seed, &band, turns) {
            return Err("there is no room at all under the windows".to_owned());
        }
        Ok(())
    }

    /// What is crossing the bottom of the window and where, when the next
    /// is due, or why none comes, in a line, for diagnostics.
    pub(super) fn describe_runners(&self) -> String {
        let now = Instant::now();
        let lift = self
            .runner_places(now)
            .into_iter()
            .find(|(figure, ..)| figure.shape.afoot())
            .map(|(_, at, size)| self.viewport.1 as f32 - at.y - size.y);
        let mut line = self.runners.runners.describe(
            now,
            santa::Wall::now(),
            self.runners_grounded(),
            self.scale,
            lift,
        );
        if self.pet_out() {
            line.push_str("; the pet's place is empty");
        }
        line.push_str("; ");
        line.push_str(&self.runners.runners.describe_storm(self.runner_snow()));
        let width = self.viewport.0 as f32;
        for (from, to, lies) in self.runner_tracks() {
            line.push_str(&format!(
                "; a snowball's track from {:.0}% to {:.0}% of the way across, lying={lies:.2} in it",
                100.0 * from / width,
                100.0 * to / width,
            ));
        }
        let band = self.runner_band();
        line.push_str(&format!(
            "; the strip under the windows is {:.1} points high",
            band.room / band.scale
        ));
        if band.pixel().is_none() {
            line.push_str(", so none can come");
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
        assert_eq!(order("carols:5").unwrap(), Order::Go(Kind::Carols, 5));
        assert_eq!(order("fox").unwrap(), Order::Go(Kind::Fox, 1));
        assert_eq!(order("snowball:9").unwrap(), Order::Go(Kind::Snowball, 9));
        assert_eq!(order("at:0.4").unwrap(), Order::At(0.4));
        assert_eq!(order("off").unwrap(), Order::Off);
        assert_eq!(order("due").unwrap(), Order::Due(None));
        assert_eq!(order("due:5").unwrap(), Order::Due(Some(5.0)));
        assert_eq!(order("due:fox").unwrap(), Order::SnowDue(Kind::Fox, 2.0));
        assert_eq!(
            order("due:fox:30").unwrap(),
            Order::SnowDue(Kind::Fox, 30.0)
        );
        let ball = Order::SnowDue(Kind::Snowball, 9.0);
        assert_eq!(order("due:snowball:9").unwrap(), ball);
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
            "due:1e300",
            "due:601",
            "due:x",
            "due:1:2",
            "due:foxy",
            "due:fox:x",
            "due:fox:-1",
            "due:fox:601",
            "due:fox:1:2",
            "due:snowball:x",
            "due:snowball:601",
            "due:reindeer",
        ] {
            assert!(order(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_tall_one_wades_to_the_knee_and_a_small_one_a_pixel_deep() {
        // A fifth of its height, no deeper than the picture of the snow
        // before its feet is high, and a pixel at the least: a figure in
        // a deep bank is never wholly in front of it.
        assert_eq!([20, 16, 12, 10].map(wades), [4, 3, 2, 2]);
        assert_eq!([9, 5, 4, 1].map(wades), [1; 4]);
        assert_eq!([21, 40, 200].map(wades), [WADES; 3]);
    }
}
