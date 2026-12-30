//! The pet (see `crate::pet`) as the window keeps and draws it: where it
//! stands above the stack, its picture, its bubble in the title bar, what
//! it is told of the sessions, and the file its moods are kept in. The
//! box its bubble is drawn as is used by others that lay a few words over
//! the window.

use super::*;
use crate::pet;

/// The pet stands on a line this many points above the first heading, and
/// each art pixel is `PET_PIXEL` points square. Only its body needs room
/// there: the rows of its pictures above that are for what it draws around
/// itself.
const PET_FEET: f32 = 3.0;
const PET_PIXEL: f32 = 2.0;
/// The window's own three buttons, at the top left of a window with a
/// title bar, end at about this x and this y, in points (with a little to
/// spare across).
pub(super) const WINDOW_BUTTONS: Vec2 = Vec2::new(72.0, 22.0);
/// The pet's bubble starts this many art pixels right of its body, and
/// keeps this many points clear of the right edge of the window.
const BUBBLE_GAP: i32 = 1;
const BUBBLE_KEEP_RIGHT: f32 = 12.0;
/// Space around the words in the bubble, in points; its corners; and its
/// colours, a little lighter than the background.
const BUBBLE_PAD: Vec2 = Vec2::new(6.0, 3.0);
pub(super) const BUBBLE_RADIUS: f32 = 6.0;
pub(super) const BUBBLE_FILL: [u8; 3] = [0x1b, 0x1e, 0x26];
pub(super) const BUBBLE_EDGE: f32 = 0.22;
/// The tail under the bubble, pointing down and back at the pet: one
/// point per character, `b` its edge and `f` the bubble's fill.
const BUBBLE_TAIL: [&str; 10] = [
    "....bffffb",
    "....bffffb",
    "...bffffb.",
    "...bfffb..",
    "..bfffb...",
    "..bffb....",
    ".bffb.....",
    ".bfb......",
    "bfb.......",
    "bb........",
];
/// The pet's moods are kept in this file in the state directory, written
/// at quit and now and then with the list of sessions.
const PET_FILE: &str = "pet.json";
const PET_SAVE_EVERY: Duration = Duration::from_secs(10 * 60);

/// The pet, and what it is drawn with.
pub(super) struct PetView {
    pub(super) life: pet::Pet,
    pub(super) sprite: TileGpu,
    pixels: wgpu::Texture,
    /// The picture in the texture now: which look and frame, whether
    /// mirrored, and what it has on.
    drawn: Option<(pet::Skin, usize, bool, pet::Worn)>,
    /// Its bubble: the words, the box behind them and the tail.
    pub(super) words: Option<Label>,
    pub(super) bubble: TileGpu,
    pub(super) tail: TileGpu,
    /// When its moods were last written down.
    saved: Instant,
}

/// Where the pet stands, in pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct PetPlace {
    /// The left edge of its room, and the top of its pictures.
    left: f32,
    top: f32,
    /// The size of an art pixel, and of a whole picture.
    pixel: f32,
    size: f32,
    /// How far it can walk, in art pixels.
    room: i32,
}

/// The tail of the pet's bubble, as RGBA.
fn bubble_tail() -> Vec<u8> {
    let fill = BUBBLE_FILL.map(f32::from);
    let edge = fill.map(|c| (c + (255.0 - c) * BUBBLE_EDGE).round() as u8);
    BUBBLE_TAIL
        .iter()
        .flat_map(|row| row.bytes())
        .flat_map(|c| match c {
            b'b' => [edge[0], edge[1], edge[2], 0xff],
            b'f' => [BUBBLE_FILL[0], BUBBLE_FILL[1], BUBBLE_FILL[2], 0xff],
            _ => [0; 4],
        })
        .collect()
}

/// Seconds since 1970, by this Mac's clock.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Workspace {
    // ---- the pet -------------------------------------------------------

    /// Where the pet stands: on a line just above the first heading of the
    /// stack, in the stack's column. None if its body has no room there
    /// (below the window's own buttons, if it has a title bar).
    pub(super) fn pet_place(&self) -> Option<PetPlace> {
        let l = &self.layout;
        let pixel = (PET_PIXEL * self.scale).round().max(1.0);
        let size = pet::WIDTH as f32 * pixel;
        let feet = (l.stack_top() - PET_FEET * self.scale).floor();
        let top = feet - pet::HEIGHT as f32 * pixel;
        let titled = self.top_inset > 0.0;
        let clear = if titled {
            WINDOW_BUTTONS.y * self.scale
        } else {
            2.0 * self.scale
        };
        let body = pet::HEIGHT - pet::body(self.pet_skin()).1;
        if feet - body as f32 * pixel < clear {
            return None;
        }
        // What it draws around itself must not reach the window's buttons.
        let mut left = l.preview_left.round();
        if titled && top < WINDOW_BUTTONS.y * self.scale {
            left = left.max((WINDOW_BUTTONS.x * self.scale).round());
        }
        let room =
            ((l.preview_left + l.preview_w - left) / pixel).floor() as i32 - pet::WIDTH as i32;
        Some(PetPlace {
            left,
            top,
            pixel,
            size,
            room: room.max(0),
        })
    }

    /// The middle of the pet's head and the row it stands on, in physical
    /// pixels, while it is in its place to be seen.
    pub(super) fn pet_stands(&self) -> Option<((f32, f32), f32)> {
        if !self.window_visible || self.panel_open() || self.pet_out() {
            return None;
        }
        let (view, place) = (self.pet.as_ref()?, self.pet_place()?);
        let x = view.life.look().x as f32 + pet::WIDTH as f32 / 2.0;
        let y = pet::HEIGHT as f32 * 0.6;
        let head = (place.left + x * place.pixel, place.top + y * place.pixel);
        Some((head, place.top + place.size))
    }

    /// The size of a bubble holding `lines` lines of `cols` characters.
    fn bubble_size(&self, cols: usize, lines: usize) -> Vec2 {
        let cell = self.term.cell_metrics();
        let text = Vec2::new(
            cols as f32 * cell.width as f32,
            lines as f32 * cell.height as f32,
        ) * self.layout.label_scale;
        (text + 2.0 * BUBBLE_PAD * self.scale).round()
    }

    /// Where the top of a bubble `height` high goes: in the title bar,
    /// which has nothing else in it there, with its lower edge at the
    /// bar's, so that its tail comes down to the pet's head just below.
    /// It is up for a while, and what is under the bar (a session's
    /// title, the tags) is not to be covered that long. Only one too high
    /// for the bar (three lines, in a window too narrow for one) reaches
    /// below it. With no title bar it is at the top of the window.
    fn bubble_top(&self, height: f32) -> f32 {
        let least = (2.0 * self.scale).round();
        if self.top_inset <= 0.0 {
            return least;
        }
        (self.top_inset - self.scale.round().max(1.0) - height)
            .round()
            .max(least)
    }

    /// Where the bubble starts, for the pet standing at `x`: so that its
    /// tail comes down over the pet's head, and clear of the window's
    /// buttons.
    fn bubble_left(&self, place: &PetPlace, x: i32) -> f32 {
        let head = pet::WIDTH as i32 / 2 + BUBBLE_GAP;
        let left =
            (place.left + (x + head) as f32 * place.pixel - BUBBLE_RADIUS * self.scale).round();
        if self.top_inset > 0.0 {
            left.max((WINDOW_BUTTONS.x * self.scale).round())
        } else {
            left
        }
    }

    /// The room the pet has: how far it can walk, and how long a line its
    /// bubble can hold wherever it stands (so a line it says always fits
    /// to its right, well short of the far end of the title bar).
    fn pet_room(&self, place: &PetPlace) -> pet::Room {
        let cell = self.term.cell_metrics().width as f32 * self.layout.label_scale;
        let mut right = self.viewport.0 as f32 - BUBBLE_KEEP_RIGHT * self.scale;
        // In the title bar it stops short of the usage readout.
        if self.top_inset > 0.0
            && let Some((_, readout)) = self.usage_params()
        {
            let left = readout.center.x - readout.size.x / 2.0;
            right = right.min(left - BUBBLE_KEEP_RIGHT * self.scale);
        }
        let space = right - self.bubble_left(place, place.room) - 2.0 * BUBBLE_PAD.x * self.scale;
        let line = (space / cell.max(1.0)).floor().max(0.0) as usize;
        // A line is wrapped only in a window too narrow for it.
        let lines = if line < 8 { 0 } else { 3 };
        pet::Room {
            width: place.room,
            line,
            lines,
        }
    }

    /// The pet's bubble as it is now: its lines, its box's top-left corner
    /// and size, and how much it shows (it fades in and out).
    pub(super) fn pet_bubble(&self) -> Option<(Vec<String>, Vec2, Vec2, f32)> {
        let view = self.pet.as_ref()?;
        let place = self.pet_place()?;
        let look = view.life.look();
        // Its time stands still while the window cannot be seen or a panel
        // is open: nothing it said then is left lying over the window.
        if !self.window_visible || self.panel_open() || self.pet_out() {
            return None;
        }
        let (text, shown) = look.bubble?;
        let room = self.pet_room(&place);
        let lines = pet::wrap(text, room.line.max(8));
        let cols = lines
            .iter()
            .map(|line| line.chars().count())
            .max()
            .filter(|&cols| cols > 0)?;
        let size = self.bubble_size(cols, lines.len());
        let left = self.bubble_left(&place, look.x);
        Some((lines, Vec2::new(left, self.bubble_top(size.y)), size, shown))
    }

    /// Whether a point is on the pet (where it is drawn, not the clear
    /// space around it) or its bubble.
    pub(super) fn pet_at(&self, point: Vec2) -> Option<Hover> {
        let view = self.pet.as_ref()?;
        let place = self.pet_place().filter(|_| !self.pet_out())?;
        if let Some((_, at, size, shown)) = self.pet_bubble()
            && shown > 0.2
            && point.cmpge(at).all()
            && point.cmplt(at + size).all()
        {
            return Some(Hover::PetBubble);
        }
        let look = view.life.look();
        let corner = Vec2::new(place.left + look.x as f32 * place.pixel, place.top);
        let local = ((point - corner) / place.pixel).floor();
        let inside = local.cmpge(Vec2::ZERO).all()
            && local
                .cmplt(Vec2::new(pet::WIDTH as f32, pet::HEIGHT as f32))
                .all();
        (inside
            && pet::solid(
                look.skin,
                look.frame,
                look.mirrored,
                look.worn(),
                local.x as i32,
                local.y as i32,
            ))
        .then_some(Hover::Pet)
    }

    /// The file the pet's moods are kept in, if this copy of the app keeps
    /// anything.
    fn pet_file(&self) -> Option<PathBuf> {
        self.options
            .state_dir
            .as_ref()
            .map(|dir| dir.join(PET_FILE))
    }

    fn new_pet(&self, now: Instant) -> PetView {
        // A pet for tests is the same every time: it keeps nothing.
        let kept = self
            .pet_file()
            .filter(|_| self.options.pet_seed.is_none())
            .and_then(|file| pet::Kept::load(&file));
        let seed = self.options.pet_seed.unwrap_or_else(pet::seed);
        let (sprite, pixels) =
            self.scene
                .create_pixels(&self.gpu, pet::WIDTH as u32, pet::HEIGHT as u32);
        let (tail, tail_pixels) = self.scene.create_pixels(
            &self.gpu,
            BUBBLE_TAIL[0].len() as u32,
            BUBBLE_TAIL.len() as u32,
        );
        Scene::write_pixels(&self.gpu, &tail_pixels, &bubble_tail());
        PetView {
            life: pet::Pet::new(seed, now, kept, unix_now()),
            sprite,
            pixels,
            drawn: None,
            words: None,
            bubble: self.scene.create_button(&self.gpu),
            tail,
            saved: now,
        }
    }

    /// Write down the pet's moods: now with `force`, otherwise only if
    /// that has not been done for a while. Only the copy of the app that
    /// remembers the sessions does, and never a pet for tests.
    pub(super) fn save_pet(&mut self, force: bool) {
        let file = self
            .owner
            .as_ref()
            .and(self.pet_file())
            .filter(|_| self.options.pet_seed.is_none());
        let (Some(view), Some(file)) = (&mut self.pet, file) else {
            return;
        };
        if !force && view.saved.elapsed() < PET_SAVE_EVERY {
            return;
        }
        view.saved = Instant::now();
        if let Err(e) = view.life.kept(unix_now()).save(&file) {
            log::warn!("could not save the pet: {e:#}");
        }
    }

    /// What the sessions are doing, for the pet.
    fn pet_world(&self, now: Instant) -> pet::World {
        let live = || self.slots.iter().filter(|slot| !slot.exited);
        // A session whose subagents work on is at work, not waiting.
        let working = |slot: &&Slot| slot.tracker.busy();
        let waiting = |slot: &&Slot| {
            slot.tracker.status() == Status::Awaiting && !slot.tracker.waiting_on_agents()
        };
        pet::World {
            sessions: live().count(),
            working: live().filter(working).count(),
            waiting: live()
                .filter(waiting)
                .map(|slot| now.saturating_duration_since(slot.tracker.since()))
                .max(),
        }
    }

    /// How the pet looks, as the setting says.
    pub(super) fn pet_skin(&self) -> pet::Skin {
        if self.options.config.shepherd {
            pet::Skin::Shepherd
        } else {
            pet::Skin::Pixel
        }
    }

    /// The day and the hour as the pet has them: this Mac's, or for a pet
    /// for tests always the same.
    pub(super) fn pet_calendar(&self) -> pet::Calendar {
        let calendar = if self.options.pet_seed.is_some() {
            pet::Calendar::fixed()
        } else {
            pet::Calendar::now()
        };
        // (In a test that keeps the window at a date, the month is that one's.)
        #[cfg(test)]
        let calendar = pet::Calendar {
            month: self.season.kept_month().unwrap_or(calendar.month),
            ..calendar
        };
        pet::Calendar {
            after_christmas: !self.in_christmas(),
            ..calendar
        }
    }

    /// Bring the pet in or put it away, as the setting says, and let its
    /// time pass. Its time stands still while the window cannot be seen, a
    /// panel is over it, or there is no room for it. Returns when it next
    /// needs drawing.
    pub(super) fn tend_pet(&mut self, now: Instant) -> Option<Instant> {
        if !self.options.config.pet {
            if self.pet.is_some() {
                self.save_pet(true);
                self.pet = None;
            }
            return None;
        }
        if self.pet.is_none() {
            self.pet = Some(self.new_pet(now));
        }
        let world = self.pet_world(now);
        let calendar = self.pet_calendar();
        // (Nor while the dog is out after the gingerbread man: he says
        // nothing from a place he is not in.)
        let room = self
            .pet_place()
            .filter(|_| self.window_visible && !self.panel_open() && !self.pet_out())
            .map(|place| self.pet_room(&place));
        let skin = self.pet_skin();
        let snow = self.pet_snow();
        let theme = self.options.config.snow;
        let costume = self.pet_costume();
        let view = self.pet.as_mut()?;
        view.life.set_skin(skin);
        view.life.observe(world, calendar);
        view.life.dress(theme);
        view.life.costume(costume);
        view.life.weather(snow);
        view.life.tick(now, room)
    }

    /// Someone used the app. Returns whether the pet changed with it.
    /// (The pointer passing over a window in the background is not
    /// someone coming back.)
    pub(super) fn pet_input(&mut self) -> bool {
        self.window_focused
            && self
                .pet
                .as_mut()
                .is_some_and(|view| view.life.input(Instant::now()))
    }

    /// Put the pet's picture in its texture when it has changed, and draw
    /// the words of its bubble when they have.
    pub(super) fn draw_pet(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let words = self.pet_bubble().map(|(lines, ..)| lines);
        let Some(view) = &mut self.pet else {
            return;
        };
        let look = view.life.look();
        let picture = (look.skin, look.frame, look.mirrored, look.worn());
        if view.drawn != Some(picture) {
            Scene::write_pixels(
                &self.gpu,
                &view.pixels,
                &pet::picture(look.skin, look.frame, look.mirrored, look.worn()),
            );
            view.drawn = Some(picture);
        }
        let Some(lines) = words else {
            view.words = None;
            return;
        };
        let text = lines.join("\n");
        if view.words.as_ref().is_some_and(|words| words.text == text) {
            return;
        }
        let cell = self.term.cell_metrics();
        let grid = Grid {
            cols: lines
                .iter()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(1) as u16,
            rows: lines.len() as u16,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: 0,
            top: 0,
        };
        let changed = lines
            .iter()
            .enumerate()
            .map(|(y, line)| {
                let cells = line
                    .chars()
                    .enumerate()
                    .map(|(x, c)| Cell {
                        x: x as u16,
                        text: if c == ' ' {
                            CellText::None
                        } else {
                            CellText::Char(c)
                        },
                        fg: LABEL_COLOR,
                        bg: None,
                        flags: 0,
                        underline: UnderlineStyle::None,
                        underline_color: LABEL_COLOR,
                    })
                    .collect();
                (y as u16, cells)
            })
            .collect();
        let mut surface = self.term.create_surface(&self.gpu, grid, true);
        let frame = Frame {
            rows: grid.rows,
            full: true,
            changed,
            bg: BACKGROUND,
            cursor: None,
            composing: None,
        };
        self.term.draw(&self.gpu, encoder, &mut surface, frame);
        let tile = self.scene.create_tile(&self.gpu, &surface.view);
        view.words = Some(Label {
            text: LabelKey::Tag(text),
            surface,
            tile,
        });
    }

    /// The pet, at 2 points to an art pixel on whole pixels.
    pub(super) fn add_pet<'a>(&'a self, tiles: &mut Vec<(&'a TileGpu, TileParams)>) {
        let (Some(view), Some(place)) = (&self.pet, self.pet_place()) else {
            return;
        };
        if self.pet_out() {
            return;
        }
        let look = view.life.look();
        let size = Vec2::splat(place.size);
        let corner = Vec2::new(place.left + look.x as f32 * place.pixel, place.top);
        tiles.push((
            &view.sprite,
            TileParams::plain((corner + size / 2.0).extend(0.0), size),
        ));
    }

    /// The pet's bubble with its tail: over the titles and tags it may lie
    /// across while it is up.
    pub(super) fn add_pet_bubble<'a>(&'a self, tiles: &mut Vec<(&'a TileGpu, TileParams)>) {
        let Some(view) = &self.pet else {
            return;
        };
        let (Some((_, at, size, shown)), Some(words)) = (self.pet_bubble(), &view.words) else {
            return;
        };
        let [r, g, b] = BUBBLE_FILL.map(|c| f32::from(c) / 255.0);
        tiles.push((
            &view.bubble,
            TileParams {
                radius: BUBBLE_RADIUS * self.scale,
                border_color: [1.0, 1.0, 1.0, BUBBLE_EDGE],
                border_width: self.scale.max(1.0),
                icon: Icon::Blank,
                fill: [r, g, b, 1.0],
                opacity: shown,
                ..TileParams::plain((at + size / 2.0).extend(0.0), size)
            },
        ));
        // The tail covers the bubble's lower edge where it joins it.
        let dot = self.scale.round().max(1.0);
        let tail = Vec2::new(BUBBLE_TAIL[0].len() as f32, BUBBLE_TAIL.len() as f32) * dot;
        let tail_at = Vec2::new(
            at.x + (BUBBLE_RADIUS * self.scale).round(),
            at.y + size.y - dot,
        );
        tiles.push((
            &view.tail,
            TileParams {
                opacity: shown,
                ..TileParams::plain((tail_at + tail / 2.0).extend(0.0), tail)
            },
        ));
        let text = Vec2::new(words.surface.width() as f32, words.surface.height() as f32)
            * self.layout.label_scale;
        tiles.push((
            &words.tile,
            TileParams {
                opacity: shown,
                ..TileParams::plain((at + size / 2.0).round().extend(0.0), text)
            },
        ));
    }

    /// For tests: `CLIP` plays one of the pet's clips now, `say:TEXT` has
    /// it say something, `winter[:N|:KIND|:longest]` has it say one of its
    /// winter lines, and `click` clicks it where it is drawn.
    pub fn pet_command(&mut self, command: &str) -> Result<()> {
        let place = self.pet_place();
        let Some(view) = &mut self.pet else {
            anyhow::bail!("the pet is turned off");
        };
        if let Some(which) = (command == "winter")
            .then_some("")
            .or_else(|| command.strip_prefix("winter:"))
        {
            view.life
                .say_winter(which)
                .map_err(|why| anyhow::anyhow!("pet:{command}: {why}"))?;
            return Ok(());
        }
        if let Some(text) = command.strip_prefix("say:") {
            view.life.show(text);
            return Ok(());
        }
        if command != "click" {
            if !view.life.play_now(command) {
                anyhow::bail!("the pet has no clip called '{command}'");
            }
            return Ok(());
        }
        let place = place.ok_or_else(|| anyhow::anyhow!("there is no room for the pet"))?;
        // The drawn art pixel nearest the middle of its body.
        let look = view.life.look();
        let middle = Vec2::new(pet::WIDTH as f32 / 2.0, pet::HEIGHT as f32 * 0.7);
        let (x, y) = (0..pet::WIDTH as i32)
            .flat_map(|x| (0..pet::HEIGHT as i32).map(move |y| (x, y)))
            .filter(|&(x, y)| pet::solid(look.skin, look.frame, look.mirrored, look.worn(), x, y))
            .min_by(|a, b| {
                let far = |(x, y): (i32, i32)| Vec2::new(x as f32, y as f32).distance(middle);
                far(*a).total_cmp(&far(*b))
            })
            .ok_or_else(|| anyhow::anyhow!("the pet is not drawn"))?;
        let point = Vec2::new(
            place.left + (look.x + x) as f32 * place.pixel,
            place.top + y as f32 * place.pixel,
        ) + place.pixel / 2.0;
        self.mouse_move(point.x, point.y);
        self.mouse_button(MouseButton::Left, true);
        self.mouse_button(MouseButton::Left, false);
        Ok(())
    }
}
