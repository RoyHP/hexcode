//! Films in the viewer: what is played while one is open, what is written
//! and drawn under it, and its keys.
//!
//! A film is a file like a picture's until it is there ([`super::Viewer`]).
//! From then on it is a [`Player`]'s: the frame that is drawn has the picture
//! shown that is due, and is told when the next is, so that the window is
//! drawn as often as the film has pictures and no more often. What the
//! player waits for comes as news, as a picture does. It goes with the
//! viewer, and with it the process that decodes it and whatever was fetched.
//!
//! An animated GIF is a picture that has a player too. It is shown as a
//! picture is until the first of its pictures has come from there, and if
//! none does.

use std::{path::PathBuf, sync::Arc, sync::atomic::AtomicBool, thread, time::Instant};

use glam::Vec2;

use super::{
    Canvas, Faces, News, Open, Owed, Picture, PictureCopy, State, Unshown, Viewer, may_pass,
    pictured,
};
use crate::{
    gpu::{Gpu, Icon, Scene, TileParams, scene::TileGpu},
    pictures::{
        self, Refusal, Stamp,
        film::{self, About, Kind, Player, Sound, Source},
    },
    popout::Win,
    session::{Key, KeyAction, KeyInput, Mods},
    workspace::Label,
};

/// The room between a film and what is written under it, in points: its line
/// is in the middle of that.
pub(super) const GAP: f32 = 30.0;
/// How high the line is, how large the knob on it, and how far from it a
/// press may be that is meant for it.
const LINE: f32 = 3.0;
const KNOB: f32 = 11.0;
const NEAR: f32 = 10.0;
/// The line is no shorter than that, however narrow the film.
const LINE_LEAST: f32 = 240.0;
/// How far the keys go back and on, in millionths of a second.
const BY: u64 = 5_000_000;

/// What is drawn of a film: the tile its pictures are put into.
pub(super) struct Screen {
    tile: TileGpu,
    texture: wgpu::Texture,
    size: (u32, u32),
}

/// What is played, while the viewer is open on something that moves.
#[derive(Default)]
pub(super) struct Reel {
    source: Option<Arc<Source>>,
    player: Option<Player>,
    screen: Option<Screen>,
    /// It could not be played: it is not tried again as it is.
    over: bool,
}

impl Reel {
    /// Whether any picture of it has been drawn.
    pub(super) fn is_shown(&self) -> bool {
        self.screen.is_some()
    }

    pub(super) fn tile(&self) -> Option<&TileGpu> {
        self.screen.as_ref().map(|screen| &screen.tile)
    }

    /// How many bytes it takes: where it is drawn from, and in memory.
    pub(super) fn weight(&self) -> usize {
        let screen = self.screen.as_ref();
        let drawn = screen.map_or(0, |screen| {
            screen.size.0 as usize * screen.size.1 as usize * 4
        });
        drawn + self.source.as_ref().map_or(0, |source| source.weight())
    }

    fn about(&self) -> Option<About> {
        self.player.as_ref()?.about()
    }

    /// Whether there is to be a line under it: unless it is known to be one
    /// picture and no more.
    pub(super) fn moves(&self) -> bool {
        self.player.is_some() && self.about().is_none_or(|about| about.moves)
    }

    /// Where it is, of how long it is, for what is written under it.
    pub(super) fn words(&self, now: Instant) -> Option<String> {
        let about = self.about().filter(|about| about.moves)?;
        let place = self.player.as_ref()?.place(now);
        Some(format!(
            "{} / {}",
            film::time_words(place),
            film::length_words(about.length)
        ))
    }
}

/// What the keys can do with what is open.
pub(super) struct Keys {
    pub plays: bool,
    pub paused: bool,
    /// Whether its sound is on, if there is any.
    pub sound: Option<bool>,
    /// It can be opened in the Mac's own player, and copied.
    pub opens: bool,
}

pub(super) fn keys(open: &Open) -> Keys {
    let about = open.reel.about().filter(|about| about.moves);
    let player = open.reel.player.as_ref();
    let heard = about.is_some_and(|about| about.sound == Sound::Some);
    Keys {
        plays: about.is_some(),
        paused: player.is_some_and(Player::is_paused),
        sound: player.filter(|_| heard).map(Player::is_heard),
        opens: file_of(open).is_some(),
    }
}

/// A film that can be handed to another app: the file it is in, or what is
/// held of one that was fetched, once that is all of it.
enum File {
    Here(PathBuf),
    Held(Arc<Source>),
}

fn file_of(open: &Open) -> Option<File> {
    let named = &open.list[open.index];
    if !named.plays() {
        return None;
    }
    let source = match &open.state {
        State::Film(film) => Some(film),
        _ => open.reel.source.as_ref(),
    };
    if let Some(film) = source {
        return match film.is_fetched() {
            false => Some(File::Here(PathBuf::from(film.at()))),
            true => film.is_whole().then(|| File::Held(film.clone())),
        };
    }
    // (One that is too large to be played here is there all the same.)
    let there = matches!(open.state, State::Failed(Refusal::FilmTooLarge(_)));
    let here = named.host.is_none() && !pictures::gaps::any(&named.path);
    (there && here).then(|| File::Here(PathBuf::from(&named.path)))
}

/// What there is to say of a film that is open, besides which it is.
pub(super) fn about_words(open: &Open, film: &Source, now: Instant) -> Vec<String> {
    let mut words = Vec::new();
    let about = open.reel.about();
    if let Some(about) = about {
        words.push(format!("{} \u{d7} {}", about.size.0, about.size.1));
    }
    words.extend(open.reel.words(now));
    let heard = open.reel.player.as_ref().is_some_and(Player::is_heard);
    match about.map(|about| about.sound) {
        Some(Sound::Some) if heard => words.push("sound on".to_owned()),
        Some(Sound::Some) => words.push("sound off".to_owned()),
        Some(Sound::Unheard) => words.push("its sound is not played here".to_owned()),
        _ => {}
    }
    let size = pictures::bytes_words(film.size());
    words.push(match film.is_whole() {
        true if about.is_none() => format!("opening\u{2026} {size}"),
        true => size,
        false => {
            let got = pictures::bytes_words(film.got());
            format!("loading\u{2026} {got} of {size}")
        }
    });
    words
}

/// Why what is open is not so much as begun: its decoder came to nothing over
/// the film in that place before, while the app has run, and nobody has asked
/// for it by name since. (It is not tried again by being stepped to, nor
/// because its file has changed.)
fn given_up(open: &Open) -> Option<Refusal> {
    let State::Film(film) = &open.state else {
        return None;
    };
    let idle = open.reel.player.is_none() && !open.reel.over && !open.asked;
    if idle { film::fell(film) } else { None }
}

/// Nothing more comes of what is open: why is said, and the film is still
/// there to be opened in another player.
fn not_played(open: &mut Open, why: Refusal, now: Instant) {
    (open.reel.player, open.reel.over) = (None, true);
    if let State::Film(film) = &open.state {
        // (Asked after as any file is that could not be shown: it may still
        // be being written.)
        open.after.unshown = Some(film.stamp());
        if film.is_whole() && may_pass(&why) && open.after.at.is_none() {
            open.after.heard(true, now);
        }
        open.reel.source = Some(film.clone());
        open.state = State::Failed(why);
        open.reel.screen = None;
    }
}

/// How large what is open is, once that is known: by the film, or by the
/// small picture of it there may be meanwhile.
pub(super) fn size_of(open: &Open) -> Option<(u32, u32)> {
    let small = || open.texture.as_ref().map(|texture| texture.picture.size);
    let about = open.reel.about().filter(|_| open.reel.is_shown());
    about.map(|about| about.size).or_else(small)
}

/// What says on a still picture that it is of a film: the sign for one, and
/// how long it is.
pub(super) fn sign(about: About) -> String {
    format!("\u{25b6} {}", film::length_words(about.length))
}

/// That sign, in the lower left corner of a picture drawn at `place` (its
/// middle and how large it is), on a face of its own.
pub(super) fn sign_tiles<'a>(
    sign: &'a Label,
    face: &'a TileGpu,
    place: (Vec2, Vec2),
    scale: f32,
) -> [(&'a TileGpu, TileParams); 2] {
    let (center, size) = place;
    let chip = Vec2::new(sign.surface.width() as f32, sign.surface.height() as f32);
    let corner = Vec2::new(center.x - size.x / 2.0, center.y + size.y / 2.0);
    let middle = corner + Vec2::new(chip.x / 2.0, -chip.y / 2.0) + Vec2::new(6.0, -6.0) * scale;
    let middle = middle.round().extend(0.0);
    [
        (
            face,
            TileParams {
                icon: Icon::Blank,
                fill: [0.03, 0.03, 0.04, 0.8],
                radius: 5.0 * scale,
                ..TileParams::plain(middle, chip)
            },
        ),
        (&sign.tile, TileParams::plain(middle, chip)),
    ]
}

/// What stands for a film: the picture that came for that, said to be as large
/// as the film; or, with none, what is known of it and nothing to draw.
pub(super) fn standing_for(
    file: Vec<u8>,
    at: String,
    stamp: Stamp,
    film: About,
    stop: &AtomicBool,
) -> Result<Picture, Refusal> {
    let picture = match file.is_empty() {
        false => pictured(file, at, stamp, true, false, stop)?,
        true => Picture {
            size: film.size,
            kept: (0, 0),
            levels: Vec::new(),
            bytes: stamp.0,
            modified: stamp.1,
            file: None,
            at,
            film: None,
            moves: None,
            text: None,
        },
    };
    Ok(Picture {
        size: film.size,
        film: Some(film),
        ..picture
    })
}

/// Open a film on this Mac, by the checks any picture is read by.
pub(super) fn opened(path: &str, file: PathBuf, lightly: bool) -> Result<Source, Refusal> {
    let opened = pictures::open_checked(path, &[file], film::MAX_HERE, lightly)?;
    let at = opened.path.to_string_lossy().into_owned();
    Ok(Source::here(opened.file, opened.size, opened.modified, at))
}

/// Say of a film on this Mac that it is there; or, for a preview, have what
/// stands for it. `have` is the one held already.
pub(super) fn read_here(
    owed: Owed<impl Fn(News)>,
    found: Result<Source, Refusal>,
    have: Option<Stamp>,
    small: bool,
    stop: &AtomicBool,
) {
    let film = match found {
        Err(why) => return owed.done(Err((why, None))),
        Ok(film) => film,
    };
    let stamp = film.stamp();
    if pictures::same_as(have, stamp.0, stamp.1) {
        return owed.done(Ok(None));
    }
    if !small {
        return owed.film(film);
    }
    let wanted = || !stop.load(std::sync::atomic::Ordering::SeqCst);
    let still = film::still(&film, pictures::PREVIEW_SIDE, &wanted);
    let picture = still
        .and_then(|still| standing_for(still.file, film.at().to_owned(), stamp, still.about, stop));
    let failed = |why| -> Unshown { (why, Some(stamp)) };
    owed.done(picture.map(Some).map_err(failed));
}

/// A file's place as an address, which is how one is copied.
fn address(path: &std::path::Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut address = b"file://".to_vec();
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                address.push(*byte);
            }
            other => address.extend(format!("%{other:02X}").bytes()),
        }
    }
    address
}

fn copied(name: String, size: (u32, u32), path: &std::path::Path) -> PictureCopy {
    PictureCopy {
        name,
        size,
        forms: vec![("public.file-url", address(path))],
    }
}

impl Viewer {
    /// Have what moves in what is open be the picture that is due. Returns
    /// when the next is.
    pub(super) fn tend_film(&mut self, win: Win, now: Instant) -> Option<Instant> {
        let seen = !self.unseen.contains(&win);
        let open = self.open.as_mut().filter(|open| open.win == win)?;
        if let Some(why) = given_up(open) {
            not_played(open, why, now);
            return None;
        }
        let player = open.reel.player.as_mut()?;
        player.seen(seen, now);
        let due = player.tend(now);
        let Some(why) = player.ended() else {
            return due;
        };
        not_played(open, why, now);
        None
    }

    /// Make ready what a window's frame draws of what is played there: have
    /// it begun, if it is there and has not been, and its latest picture in
    /// its tile.
    pub(super) fn draw_film(&mut self, canvas: Canvas, gpu: &Gpu, scene: &Scene) {
        let Some((_, room)) = self.room(canvas) else {
            return;
        };
        let speakers = self.speakers;
        let (news, waker) = (self.news.0.clone(), self.waker.clone());
        let Some(open) = &mut self.open else { return };
        if given_up(open).is_some() {
            // (It is said to be with the next frame.)
            let _ = news.send(News::Moved);
            return waker();
        }
        let (source, kind) = match &open.state {
            State::Film(film) => (film, Kind::Movie),
            State::Ready(picture) => match &picture.moves {
                Some(moves) => (moves, Kind::Gif),
                None => return open.reel = Reel::default(),
            },
            _ => return,
        };
        let now = Instant::now();
        let room = (room.x.max(1.0) as u32, room.y.max(1.0) as u32);
        if let Some(host) = &open.list[open.index].host {
            source.is_on(host);
        }
        let reel = &mut open.reel;
        let same = |held: &Arc<Source>| Arc::ptr_eq(held, source);
        if !reel.source.as_ref().is_some_and(same) {
            *reel = Reel {
                source: Some(source.clone()),
                ..Reel::default()
            };
        }
        let wake = move || {
            let _ = news.send(News::Moved);
            waker();
        };
        match &mut reel.player {
            None if reel.over => return,
            // (A GIF then stays the picture it is.)
            None if !open.asked && film::fell(source).is_some() => return reel.over = true,
            None => {
                let wake = Arc::new(wake);
                film::forget(source);
                let player = Player::new(source.clone(), kind, room, speakers, wake);
                (reel.player, open.asked) = (Some(player), false);
            }
            Some(player) => {
                // (What comes of another size comes with the frames, of which
                // there may be none for now.)
                if player.resize(room, now) {
                    wake();
                }
            }
        }
        let Some(player) = &mut reel.player else {
            return;
        };
        if let Some(frame) = player.fresh() {
            let (w, h) = frame.size;
            if reel
                .screen
                .as_ref()
                .is_none_or(|screen| screen.size != frame.size)
            {
                let (tile, texture) = scene.create_film(gpu, w, h);
                reel.screen = Some(Screen {
                    tile,
                    texture,
                    size: frame.size,
                });
            }
            if let Some(screen) = &reel.screen {
                Scene::write_pixels(gpu, &screen.texture, &frame.pixels);
            }
            player.drawn(frame);
        }
    }

    /// The line under what is played: where it begins, in pixels, and how
    /// long it is.
    fn line(&self, canvas: Canvas) -> Option<(Vec2, f32)> {
        let open = self.open.as_ref().filter(|open| open.win == canvas.win)?;
        open.reel.about().filter(|about| about.moves)?;
        let (center, size) = self.open_place(canvas)?;
        let most = canvas.viewport.0 as f32 - 2.0 * super::MARGIN * canvas.scale;
        let long = size.x.max(LINE_LEAST * canvas.scale).min(most.max(1.0));
        let y = center.y + size.y / 2.0 + GAP * canvas.scale / 2.0;
        Some((Vec2::new(center.x - long / 2.0, y).round(), long))
    }

    /// The line as it is drawn: all of it, what has come of the film, and
    /// how far it is; and the knob there.
    pub(super) fn line_tiles<'a>(
        &'a self,
        canvas: Canvas,
        faces: &'a Faces,
    ) -> Vec<(&'a TileGpu, TileParams)> {
        let parts = || {
            let (from, long) = self.line(canvas)?;
            let open = self.open.as_ref()?;
            let player = open.reel.player.as_ref()?;
            let length = player.about()?.length.max(1);
            let there = match &open.state {
                State::Film(film) => film.got() as f32 / film.size().max(1) as f32,
                _ => 1.0,
            };
            let place = player.place(Instant::now()) as f64 / length as f64;
            Some((from, long, there, (place as f32).clamp(0.0, 1.0)))
        };
        let Some((from, long, there, place)) = parts() else {
            return Vec::new();
        };
        let s = canvas.scale;
        let part = |to: f32, solid: f32| {
            let size = Vec2::new((long * to).max(1.0), (LINE * s).round().max(1.0));
            let middle = Vec2::new(from.x + size.x / 2.0, from.y);
            TileParams {
                icon: Icon::Blank,
                fill: [1.0, 1.0, 1.0, solid],
                radius: size.y / 2.0,
                ..TileParams::plain(middle.extend(0.0), size)
            }
        };
        let knob = TileParams {
            icon: Icon::Blank,
            fill: [1.0, 1.0, 1.0, 1.0],
            radius: KNOB * s / 2.0,
            ..TileParams::plain(
                Vec2::new(from.x + long * place, from.y).extend(0.0),
                Vec2::splat(KNOB * s),
            )
        };
        let [all, come, played, on_it] = &faces.line;
        vec![
            (all, part(1.0, 0.16)),
            (come, part(there, 0.18)),
            (played, part(place, 0.85)),
            (on_it, knob),
        ]
    }

    /// A press at `at` in a window, if it is on the line there: the film goes
    /// to that place.
    pub(super) fn pressed_line(&mut self, canvas: Canvas, at: Vec2) -> bool {
        let Some((from, long)) = self.line(canvas) else {
            return false;
        };
        let near = NEAR * canvas.scale;
        let on_it =
            (at.y - from.y).abs() <= near && (from.x - near..=from.x + long + near).contains(&at.x);
        on_it && self.dragged_to(canvas, at)
    }

    /// The pointer is at `at`, and drags along the line.
    pub(super) fn dragged_to(&mut self, canvas: Canvas, at: Vec2) -> bool {
        let Some((from, long)) = self.line(canvas) else {
            return false;
        };
        let part = f64::from(((at.x - from.x) / long.max(1.0)).clamp(0.0, 1.0));
        self.seek(|_, length| (length as f64 * part) as u64)
    }

    /// Have what is played go to a place, given where it is and how long it
    /// is.
    fn seek(&mut self, to: impl FnOnce(u64, u64) -> u64) -> bool {
        let now = Instant::now();
        let player = self
            .open
            .as_mut()
            .and_then(|open| open.reel.player.as_mut());
        let Some((player, about)) = player.and_then(|player| {
            let about = player.about().filter(|about| about.moves)?;
            Some((player, about))
        }) else {
            return false;
        };
        player.seek(to(player.place(now), about.length), now);
        true
    }

    /// Pause what is played, or have it go on.
    pub(super) fn toggle_film(&mut self) -> bool {
        let player = self
            .open
            .as_mut()
            .and_then(|open| open.reel.player.as_mut());
        let player = player.filter(|player| player.about().is_some_and(|about| about.moves));
        let Some(player) = player else { return false };
        player.pause(!player.is_paused(), Instant::now());
        true
    }

    /// A key that is what is played's own: the space bar, M, and the arrows
    /// with Shift. (By themselves those go to the next file.) Whether it was
    /// one.
    pub(super) fn film_key(&mut self, key: Key, input: &KeyInput) -> bool {
        let pressed = input.action == KeyAction::Press;
        let shift = input.mods.contains(Mods::SHIFT);
        match key {
            Key::Space => pressed && self.toggle_film(),
            Key::M if pressed => {
                let player = self
                    .open
                    .as_mut()
                    .and_then(|open| open.reel.player.as_mut());
                let Some(player) = player else { return false };
                player.hear(!player.is_heard(), Instant::now());
                true
            }
            Key::ArrowLeft if shift => self.seek(|at, _| at.saturating_sub(BY)),
            Key::ArrowRight if shift => self.seek(|at, length| (at + BY).min(length)),
            _ => false,
        }
    }

    /// The file to open in the Mac's own player, if a film is open: none, if
    /// there is none to open or it has to be written first, and is then
    /// opened when it has been.
    pub(super) fn film_to_open(&mut self) -> Option<Option<PathBuf>> {
        let open = self.open.as_ref()?;
        if !open.list[open.index].plays() {
            return None;
        }
        Some(match file_of(open) {
            Some(File::Here(path)) => Some(path),
            Some(File::Held(film)) => {
                self.write_film(film, News::Written);
                None
            }
            None => None,
        })
    }

    /// Put the film that is open on the clipboard, as a file. Whether one is.
    pub(super) fn copy_film(&mut self) -> bool {
        let Some(open) = &self.open else { return false };
        if !open.list[open.index].plays() {
            return false;
        }
        let size = open.reel.about().map_or((0, 0), |about| about.size);
        let name = open.name();
        match file_of(open) {
            Some(File::Here(path)) => self.copied = Some(copied(name, size, &path)),
            Some(File::Held(film)) => {
                self.write_film(film, move |path| News::Copied(copied(name, size, &path)));
            }
            None => {}
        }
        true
    }

    /// Write a film that was fetched to a file of the app's own, off this
    /// thread, and have it told when it is there.
    fn write_film(
        &mut self,
        film: Arc<Source>,
        tell: impl FnOnce(PathBuf) -> News + Send + 'static,
    ) {
        let at = film.at().to_owned();
        let Some(path) = self.place_for(&at) else {
            return;
        };
        let (news, waker) = (self.news.0.clone(), self.waker.clone());
        let work = move || {
            // (Beside its place, and then put there: one that is open in
            // another app is left as it is.)
            let mut part = path.clone().into_os_string();
            part.push(format!(".{:?}", thread::current().id()));
            let part = PathBuf::from(part);
            let wrote = film.write_to(&part);
            match wrote.and_then(|()| std::fs::rename(&part, &path)) {
                Ok(()) => {
                    let _ = news.send(tell(path));
                    waker();
                }
                Err(e) => {
                    log::warn!("a film could not be written to be opened: {e}");
                    let _ = std::fs::remove_file(&part);
                }
            }
        };
        let _ = thread::Builder::new().name("film copy".into()).spawn(work);
    }

    /// A window can be seen, or not: nothing plays on in one that cannot.
    pub(in crate::workspace) fn seen(&mut self, win: Win, seen: bool) {
        self.unseen.retain(|on| *on != win);
        if !seen {
            self.unseen.push(win);
        }
        if let Some(open) = self.open.as_mut().filter(|open| open.win == win)
            && let Some(player) = &mut open.reel.player
        {
            player.seen(seen, Instant::now());
        }
    }

    /// Whether a film is heard at this moment.
    pub(in crate::workspace) fn sounds(&self) -> bool {
        let player = self.open.as_ref().and_then(|o| o.reel.player.as_ref());
        player.is_some_and(Player::sounds)
    }

    /// Let the sound of films be heard, once somebody turns it on.
    pub(in crate::workspace) fn let_be_heard(&mut self, speakers: film::sound::Speakers) {
        self.speakers = Some(speakers);
    }

    pub(super) fn describe_film(
        &self,
        canvas_of: &impl Fn(Win) -> Option<Canvas>,
    ) -> Option<String> {
        let open = self.open.as_ref()?;
        let player = open.reel.player.as_ref()?;
        let line = canvas_of(open.win).and_then(|canvas| {
            let (from, long) = self.line(canvas)?;
            let s = canvas.scale;
            let (x, y) = (from.x / s, from.y / s);
            Some(format!(" line={x:.0},{y:.0} long={:.0}", long / s))
        });
        let shown = open.reel.screen.as_ref().map(|screen| {
            let (w, h) = screen.size;
            format!(" screen={w}x{h}")
        });
        Some(format!(
            "viewer film: {}{}{}",
            player.describe(Instant::now()),
            shown.unwrap_or_default(),
            line.unwrap_or_default()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        session::MouseButton,
        workspace::{
            Launch, Workspace,
            dictating::tests::{Alone, workspace},
            viewer::{After, Named, Over, Page, caption_lines, chip_words},
        },
    };
    use std::time::Duration;

    const LONG: Duration = Duration::from_secs(120);
    const FILM: &[u8] = include_bytes!("../../pictures/film/samples/sample.mp4");
    const SILENT: &[u8] = include_bytes!("../../pictures/film/samples/late.mp4");
    const TURNED: &[u8] = include_bytes!("../../pictures/film/samples/turned.mp4");
    const GIF: &[u8] = include_bytes!("../../pictures/film/samples/moving.gif");

    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hexcode-films-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        std::fs::canonicalize(&dir).expect("its real path")
    }

    /// A window with a session in it that has written `lines`, and somebody
    /// at it.
    struct Desk {
        w: Alone,
        view: wgpu::TextureView,
        dir: PathBuf,
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Desk {
        /// `{}` in the lines is the folder the files are in, which are given
        /// by their names. None on a machine with nothing to draw by, or to play
        /// a film by.
        fn new(test: &str, files: &[(&str, &[u8])], lines: &str) -> Option<Self> {
            if !film::tests::films_here() {
                return None;
            }
            let mut w = workspace()?;
            let dir = scratch(test);
            for (name, bytes) in files {
                std::fs::write(dir.join(name), bytes).unwrap();
            }
            let print = format!("printf '{lines}\\r\\nthat is all'; cat");
            let launch = Launch::Command {
                argv: vec!["/bin/sh".to_owned(), "-c".to_owned(), print],
                cwd: Some(dir.clone()),
            };
            let id = w.spawn(launch).unwrap();
            w.activate(id);
            let view = crate::headless::offscreen_target(&w.gpu, (800, 600)).1;
            let mut desk = Self { w, view, dir };
            desk.until("what it writes", |w| {
                w.slot(id)
                    .unwrap()
                    .session
                    .text_cell("that is all")
                    .is_some()
            });
            desk.until("its place", |w| {
                w.picture_spot(Win::Main, "that is").is_some()
            });
            Some(desk)
        }

        fn frame(&mut self) {
            self.w.pump();
            self.w.render_in(Win::Main, &self.view).unwrap();
        }

        /// Frames as they come, until something is so.
        fn until(&mut self, what: &str, done: impl Fn(&Workspace) -> bool) {
            let began = Instant::now();
            while !done(&self.w) {
                assert!(began.elapsed() < LONG, "{what}: {:?}", self.said());
                self.frame();
                thread::sleep(Duration::from_millis(4));
            }
        }

        fn said(&self) -> Vec<String> {
            self.w.describe_viewer()
        }

        fn press(&mut self, at: (f32, f32)) {
            self.w.mouse_move_in(Win::Main, at.0, at.1);
            self.w.mouse_button_in(Win::Main, MouseButton::Left, true);
            self.w.mouse_button_in(Win::Main, MouseButton::Left, false);
        }

        fn click(&mut self, text: &str) {
            let at = self.w.picture_spot(Win::Main, text).expect("in sight");
            self.press(at);
        }

        fn key(&mut self, key: Key, mods: Mods) {
            let input = KeyInput {
                key,
                mods,
                action: KeyAction::Press,
                text: None,
                unshifted: None,
                consumed_mods: Mods::empty(),
            };
            self.w.key_in(Win::Main, &input);
        }

        fn player(&self) -> &Player {
            let open = self.w.viewer.open.as_ref().expect("open");
            open.reel.player.as_ref().expect("played")
        }

        fn about(&self) -> String {
            let open = self.w.viewer.open.as_ref().expect("open");
            caption_lines(open, 200, Instant::now())[1].0.clone()
        }

        fn plays(&mut self) -> u32 {
            self.until("a film", |w| {
                let open = w.viewer.open.as_ref();
                open.is_some_and(|open| open.reel.is_shown() && open.reel.about().is_some())
            });
            self.player().pid().expect("a process")
        }
    }

    fn there(pid: u32) -> bool {
        // SAFETY: signal 0 delivers nothing.
        unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
    }

    #[test]
    fn a_film_is_opened_played_paused_moved_in_and_closed() {
        let files = [
            ("a b.mp4", FILM),
            ("c.png", b"no picture"),
            ("d.mov", SILENT),
        ];
        // (Its mark and its size say where a path with a space in it ends.)
        let lines = "\u{203a} [file] a b.mp4 (8.5KB)\\r\\n\\r\\nc.png d.mov\\r\\n";
        let Some(mut desk) = Desk::new("play", &files, lines) else {
            return;
        };
        desk.click("a b.mp4");
        let pid = desk.plays();
        // By itself, in silence, and saying so.
        assert!(!desk.player().is_paused());
        let said = desk.about();
        assert!(said.starts_with("128 \u{d7} 96  \u{b7}  0:0"), "{said}");
        assert!(said.contains(" / 0:02  \u{b7}  sound off  \u{b7}  8.5 KB  \u{b7}  1 of 3"));
        let shown = desk.player().shown;
        desk.until("more of it", |w| {
            let open = w.viewer.open.as_ref().unwrap();
            open.reel.player.as_ref().unwrap().shown > shown + 25
        });
        // The space bar, and then a click on it.
        for by_key in [true, false] {
            for paused in [true, false] {
                if by_key {
                    desk.key(Key::Space, Mods::empty());
                } else {
                    let place = desk.w.viewer.open_place(desk.w.main_canvas());
                    desk.press(place.unwrap().0.into());
                }
                assert_eq!(desk.player().is_paused(), paused, "{by_key}");
            }
        }
        desk.key(Key::Space, Mods::empty());
        // Shift and the arrows go back and on in it, and no further than it
        // goes; by themselves they go to the next.
        desk.key(Key::ArrowLeft, Mods::SHIFT);
        assert_eq!(desk.player().place(Instant::now()), 0);
        desk.key(Key::ArrowRight, Mods::SHIFT);
        assert_eq!(desk.player().place(Instant::now()), 1_999_999);
        // A press on its line, and dragged along that.
        let canvas = desk.w.main_canvas();
        let (from, long) = desk.w.viewer.line(canvas).expect("a line");
        let at = |part: f32| (from.x + long * part, from.y + 2.0);
        let (x, y) = at(0.25);
        desk.w.mouse_move_in(Win::Main, x, y);
        desk.w.mouse_button_in(Win::Main, MouseButton::Left, true);
        let place = |desk: &Desk| desk.player().place(Instant::now());
        assert!(place(&desk).abs_diff(500_000) < 10_000, "{}", place(&desk));
        let (x, y) = at(0.75);
        assert!(desk.w.mouse_move_in(Win::Main, x, y + 300.0));
        assert!(
            place(&desk).abs_diff(1_500_000) < 10_000,
            "{}",
            place(&desk)
        );
        desk.w.mouse_button_in(Win::Main, MouseButton::Left, false);
        // (Let go, it is not dragged any more.)
        desk.w.mouse_move_in(Win::Main, from.x, y);
        assert!(place(&desk).abs_diff(1_500_000) < 10_000);
        assert!(
            desk.w.viewer_over(Win::Main),
            "a press on the line is none beside it"
        );
        // Its sound, which nobody hears here.
        desk.key(Key::M, Mods::empty());
        assert!(desk.player().is_heard() && desk.about().contains("sound on"));
        // It is what is to be heard for as long as it is not paused, moved or not.
        for _ in 0..2 {
            assert_eq!(desk.w.wants_quiet(), !desk.player().is_paused());
            desk.w.mouse_button_in(Win::Main, MouseButton::Left, true);
            desk.w.mouse_move_in(Win::Main, from.x + 9.0, y);
            assert_eq!(desk.w.wants_quiet(), !desk.player().is_paused());
            desk.w.mouse_button_in(Win::Main, MouseButton::Left, false);
            desk.key(Key::Space, Mods::empty());
        }
        assert!(desk.w.viewer.speakers.is_none());
        assert!(
            desk.said()
                .iter()
                .any(|line| line.contains("heard=by nobody"))
        );
        // The next is no picture, and the one after is another film.
        desk.key(Key::ArrowRight, Mods::empty());
        assert!(desk.w.viewer.open.as_ref().unwrap().reel.player.is_none());
        desk.until("its process to be gone", |_| !there(pid));
        desk.key(Key::ArrowRight, Mods::empty());
        let pid = desk.plays();
        assert!(!desk.player().is_paused());
        let said = desk.about();
        assert!(!said.contains("sound") && said.contains("3 of 3"), "{said}");
        // Closed, nothing of it is left.
        desk.key(Key::Escape, Mods::empty());
        assert!(!desk.w.viewer_over(Win::Main));
        desk.until("its process to be gone", |_| !there(pid));
        assert_eq!(desk.w.viewer.drawn_bytes(), 0);
    }

    #[test]
    fn a_film_does_not_play_on_in_a_window_that_cannot_be_seen() {
        let Some(mut desk) = Desk::new("hidden", &[("a.mp4", FILM)], "a.mp4") else {
            return;
        };
        desk.click("a.mp4");
        desk.plays();
        desk.w.set_visible_in(Win::Main, false);
        let at = desk.player().place(Instant::now());
        thread::sleep(Duration::from_millis(300));
        assert_eq!(desk.player().place(Instant::now()), at);
        assert!(!desk.player().is_paused(), "it is not said to be paused");
        desk.w.set_visible_in(Win::Main, true);
        let shown = desk.player().shown;
        desk.until("more of it", |w| {
            let open = w.viewer.open.as_ref().unwrap();
            open.reel.player.as_ref().unwrap().shown > shown + 3
        });
    }

    #[test]
    fn a_paused_film_asks_for_no_frame_and_one_that_plays_for_its_own() {
        let Some(mut desk) = Desk::new("frames", &[("a.mov", SILENT)], "a.mov") else {
            return;
        };
        desk.click("a.mov");
        desk.plays();
        desk.key(Key::Space, Mods::empty());
        let now = Instant::now();
        // (What is asked after its file, for a while, is none of the film's.)
        desk.w.viewer.open.as_mut().unwrap().after = After::default();
        desk.until("all there is room for", |w| {
            w.describe_viewer()
                .iter()
                .any(|line| line.contains("waiting=5"))
        });
        assert_eq!(desk.w.viewer.tend_film(Win::Main, now), None);
        desk.key(Key::Space, Mods::empty());
        let now = Instant::now();
        let due = desk.w.viewer.tend_film(Win::Main, now).expect("the next");
        assert!(
            due > now && due <= now + Duration::from_millis(100),
            "{:?}",
            due - now
        );
    }

    #[test]
    fn a_film_that_cannot_be_played_says_so_and_offers_the_macs_own_player() {
        let sound = include_bytes!("../../pictures/film/samples/sound.mp4");
        let files = [
            ("a.mp4", &sound[..]),
            ("b.mp4", &b"#!/bin/sh\necho hello"[..]),
        ];
        let Some(mut desk) = Desk::new("not", &files, "a.mp4 b.mp4") else {
            return;
        };
        desk.click("a.mp4");
        let failed = |w: &Workspace| {
            let open = w.viewer.open.as_ref();
            open.is_some_and(|open| matches!(open.state, State::Failed(_)))
        };
        desk.until("a reason", failed);
        let lines = |desk: &Desk| -> Vec<String> {
            let open = desk.w.viewer.open.as_ref().unwrap();
            let lines = caption_lines(open, 200, Instant::now()).into_iter();
            lines.map(|(line, _)| line).collect()
        };
        let said = lines(&desk);
        assert!(
            said[1].starts_with("not played here: there are no pictures in it"),
            "{said:?}"
        );
        assert!(
            said[2].contains("Return: open in QuickTime Player"),
            "{said:?}"
        );
        assert!(!said[2].contains("Space"), "{said:?}");
        desk.key(Key::Enter, Mods::empty());
        let files = desk.w.take_files().0;
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, desk.dir.join("a.mp4"));
        // (What would be run for that is `links::open_command`'s to say.)
        let run = crate::links::open_command(&files[0], false, None, "/bin/zsh").unwrap();
        let at = desk.dir.join("a.mp4");
        assert_eq!(
            run[1..],
            ["-b", "com.apple.QuickTimePlayerX", at.to_str().unwrap()]
        );
        // What is no film at all is handed to nobody.
        desk.key(Key::ArrowRight, Mods::empty());
        desk.until("a reason", failed);
        let said = lines(&desk);
        assert!(
            said[1].starts_with("not a video, whatever it is called"),
            "{said:?}"
        );
        assert!(!said[2].contains("QuickTime"), "{said:?}");
        desk.key(Key::Enter, Mods::empty());
        assert!(desk.w.take_files().0.is_empty());
    }

    #[test]
    fn a_film_still_being_written_plays_once_it_is_whole_and_another_in_its_place_after_it() {
        let half = &SILENT[..SILENT.len() / 2];
        let Some(mut desk) = Desk::new("written", &[("a.mp4", half)], "a.mp4") else {
            return;
        };
        desk.click("a.mp4");
        desk.until("a reason", |w| {
            let open = w.viewer.open.as_ref();
            open.is_some_and(|open| matches!(open.state, State::Failed(_)))
        });
        std::fs::write(desk.dir.join("a.mp4"), SILENT).unwrap();
        desk.plays();
        assert!(!desk.about().contains("sound"));
        // Written over, and then another put in its place: it is the new one
        // that plays.
        std::fs::write(desk.dir.join("a.mp4"), TURNED).unwrap();
        desk.until("the one written over it", |w| {
            let open = w.viewer.open.as_ref().unwrap();
            open.reel
                .about()
                .is_some_and(|about| about.size == (96, 128))
        });
        std::fs::write(desk.dir.join("new"), FILM).unwrap();
        std::fs::rename(desk.dir.join("new"), desk.dir.join("a.mp4")).unwrap();
        desk.until("the other", |w| {
            let open = w.viewer.open.as_ref().unwrap();
            open.reel
                .about()
                .is_some_and(|about| about.sound == Sound::Some)
        });
    }

    #[test]
    fn a_gif_that_moves_plays_and_is_a_picture_all_the_same() {
        let still = include_bytes!("../../pictures/samples/sample.gif");
        let files = [("a.gif", GIF), ("b.gif", &still[..])];
        let Some(mut desk) = Desk::new("gif", &files, "a.gif b.gif") else {
            return;
        };
        desk.click("a.gif");
        desk.plays();
        let said = desk.about();
        assert!(
            said.starts_with("64 \u{d7} 48  \u{b7}  0:0") && said.contains("/ 0:01"),
            "{said}"
        );
        // Return is Preview's, and what is copied is the picture.
        desk.key(Key::Enter, Mods::empty());
        let files = desk.w.take_files().0;
        let run = crate::links::open_command(&files[0], false, None, "/bin/zsh").unwrap();
        assert_eq!(run[2], "com.apple.Preview");
        desk.key(Key::C, Mods::SUPER);
        let copy = std::cell::RefCell::new(None);
        desk.until("a copy", |_| true);
        let began = Instant::now();
        while copy.borrow().is_none() {
            assert!(began.elapsed() < LONG);
            desk.frame();
            *copy.borrow_mut() = desk.w.take_picture_copy();
        }
        let copy = copy.into_inner().unwrap();
        assert_eq!(copy.forms, [("com.compuserve.gif", GIF.to_vec())]);
        // One that does not move has nothing to play.
        desk.key(Key::ArrowRight, Mods::empty());
        desk.until("the other", |w| {
            matches!(w.viewer.open.as_ref().unwrap().state, State::Ready(_))
        });
        for _ in 0..5 {
            desk.frame();
        }
        let open = desk.w.viewer.open.as_ref().unwrap();
        assert!(open.reel.player.is_none());
        assert!(!desk.about().contains(" / "), "{}", desk.about());
    }

    #[test]
    fn the_preview_of_a_film_is_a_sign_and_its_length() {
        let Some(mut desk) = Desk::new("preview", &[("a.mp4", FILM)], "a.mp4") else {
            return;
        };
        let (x, y) = desk.w.picture_spot(Win::Main, "a.mp4").unwrap();
        desk.w.mouse_move_in(Win::Main, x, y);
        desk.until("its preview", |w| {
            let preview = w.viewer.preview.as_ref();
            preview.is_some_and(|p| p.chip.is_some() && matches!(p.state, Some(State::Ready(_))))
        });
        let preview = desk.w.viewer.preview.as_ref().unwrap();
        let Some(State::Ready(picture)) = &preview.state else {
            panic!("{:?}", desk.said());
        };
        assert_eq!((picture.size, picture.kept), ((128, 96), (0, 0)));
        assert!(!picture.is_drawn() && preview.texture.is_none());
        assert_eq!(picture.bytes, FILM.len() as u64);
        let words = chip_words(preview.state.as_ref().unwrap(), None);
        assert_eq!(words.as_deref(), Some("\u{25b6} 0:02"));
        // Drawn as words are, no larger than they take.
        let canvas = desk.w.main_canvas();
        let (_, size) = desk.w.viewer.preview_place(canvas).expect("a place");
        let chip = preview.chip.as_ref().unwrap();
        let words = (chip.surface.width() as f32, chip.surface.height() as f32);
        assert_eq!((size.x, size.y), words);
        assert_eq!(desk.w.viewer.drawn_bytes(), 0);
        // Nothing plays for it.
        assert!(desk.w.viewer.open.is_none());
        // With a picture (see `film::still`) that is what is shown, as large
        // as the film is said to be.
        let about = picture.film.unwrap();
        let file = include_bytes!("../../pictures/samples/sample.gif").to_vec();
        let stop = AtomicBool::new(false);
        let at = "/films/a.mp4".to_owned();
        let pictured = standing_for(file, at, (5, 1), about, &stop).unwrap();
        assert!(pictured.is_drawn() && pictured.size == (128, 96));
        assert_eq!(pictured.film, Some(about));
    }

    fn fetched(film: &[u8]) -> (Viewer, Arc<Source>) {
        let mut viewer = Viewer::new(Arc::new(|| {}));
        let at = "/films/of mine/a.mp4".to_owned();
        let source = Arc::new(Source::coming(film.len() as u64, 1, at));
        viewer.open = Some(Open {
            win: Win::Main,
            over: Over::Terminal,
            session: 1,
            machine: Some("mini".to_owned()),
            list: vec![Named {
                host: Some("dev@mini.local".to_owned()),
                path: "~/of mine/a.mp4".to_owned(),
                bases: Vec::new(),
                small: false,
            }],
            index: 0,
            state: State::Film(source.clone()),
            after: After::default(),
            texture: None,
            reel: Reel::default(),
            page: Page::default(),
            asked: true,
            caption: None,
            caption_cells: 0,
        });
        (viewer, source)
    }

    /// The fault was: stepped away from and back to within a frame, it stayed
    /// at "loading" until all of it had come, and was then fetched again.
    #[test]
    fn a_film_stepped_away_from_and_back_to_while_it_comes_is_shown_on() {
        let (mut viewer, film) = fetched(FILM);
        let open = viewer.open.as_mut().unwrap();
        let named = open.list[0].clone();
        let other = Named {
            path: "~/of mine/b.png".to_owned(),
            ..named.clone()
        };
        open.list.push(other);
        open.state = State::Loading { got: 0, of: 0 };
        let job = |named: &Named| super::super::Job {
            named: named.clone(),
            session: 1,
            have: None,
        };
        let now = Instant::now();
        let (_, stop) = viewer.reads.ask(job(&named)).expect("room for it");
        viewer
            .news
            .0
            .send(News::Film(named.clone(), film.clone()))
            .unwrap();
        viewer.pump(|_| None, now);
        let shows = |viewer: &Viewer| match &viewer.open.as_ref().unwrap().state {
            State::Film(shown) => Arc::ptr_eq(shown, &film),
            _ => false,
        };
        assert!(shows(&viewer) && film.push(&FILM[..5000]));
        // Right, and Left before the next frame: it is what is coming.
        assert!(viewer.step(true, None, now) && !shows(&viewer));
        assert!(viewer.step(false, None, now) && shows(&viewer));
        assert!(!stop.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(viewer.reads.going.len(), 2);
        assert!(viewer.reads.going.iter().all(|one| one.again.is_none()));
        // All of it is here, and it is not asked for again but for its file.
        assert!(film.push(&FILM[5000..]));
        viewer.news.0.send(News::FilmWhole(named.clone())).unwrap();
        viewer.pump(|_| None, now);
        assert!(shows(&viewer));
        assert!(viewer.reads.film(&named).is_none());
        // One that was stopped by then is none to go on with.
        let (_, stop) = viewer.reads.ask(job(&named)).expect("room for it");
        viewer.reads.begins(&named, &film);
        assert!(viewer.reads.film(&named).is_some());
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(viewer.reads.film(&named).is_none());
    }

    #[test]
    fn a_film_its_decoder_refused_is_played_again_only_for_somebody_who_asks_for_it() {
        // (Its words are for the stand-in for a decoder: see the tests of
        // `pictures::film`.)
        let bad = film::tests::that_makes_it(SILENT, "refuse 2");
        let files = [("a.mp4", &bad[..]), ("b.mp4", SILENT)];
        let Some(mut desk) = Desk::new("refused", &files, "a.mp4 b.mp4") else {
            return;
        };
        let why = |w: &Workspace| match &w.viewer.open.as_ref()?.state {
            State::Failed(why) => Some(why.words(None)),
            _ => None,
        };
        let refused = "could not be decoded: the decoder makes nothing of a picture in it";
        let lines = |desk: &Desk| {
            let open = desk.w.viewer.open.as_ref().unwrap();
            let lines = caption_lines(open, 200, Instant::now()).into_iter();
            lines.map(|(line, _)| line).collect::<Vec<_>>()
        };
        desk.click("a.mp4");
        desk.until("it to be given up", |w| why(w).is_some());
        assert_eq!(why(&desk.w).as_deref(), Some(refused));
        assert!(lines(&desk)[2].contains("Return: open in QuickTime Player"));
        // The next plays; and back at the first, nothing is so much as begun.
        desk.key(Key::ArrowRight, Mods::empty());
        desk.plays();
        desk.key(Key::ArrowLeft, Mods::empty());
        let began = Instant::now();
        while why(&desk.w).is_none() {
            assert!(began.elapsed() < LONG);
            desk.frame();
            let open = desk.w.viewer.open.as_ref().unwrap();
            assert!(open.reel.player.is_none(), "it was tried again");
        }
        assert_eq!(why(&desk.w).as_deref(), Some(refused));
        // Still there to be opened elsewhere.
        assert!(lines(&desk)[2].contains("Return: open in QuickTime Player"));
        desk.key(Key::Enter, Mods::empty());
        assert_eq!(desk.w.take_files().0.len(), 1);
        // Clicked, it is played once more.
        desk.key(Key::Escape, Mods::empty());
        thread::sleep(Duration::from_millis(600));
        desk.click("a.mp4");
        desk.until("another try", |w| {
            let open = w.viewer.open.as_ref();
            open.is_some_and(|open| open.reel.player.is_some())
        });
        desk.until("it to be given up", |w| why(w).is_some());
        // With another file in its place, a good one, it waits for that as
        // well: it is seen that there is another, and nothing is begun.
        std::fs::write(desk.dir.join("new"), SILENT).unwrap();
        std::fs::rename(desk.dir.join("new"), desk.dir.join("a.mp4")).unwrap();
        let began = Instant::now();
        loop {
            assert!(began.elapsed() < LONG);
            desk.frame();
            let open = desk.w.viewer.open.as_ref().unwrap();
            assert!(open.reel.player.is_none(), "it was begun by itself");
            let unshown = open
                .after
                .unshown
                .is_some_and(|(size, _)| size == SILENT.len() as u64);
            if unshown && why(&desk.w).is_some() {
                break;
            }
        }
        assert_eq!(why(&desk.w).as_deref(), Some(refused));
        desk.key(Key::Escape, Mods::empty());
        thread::sleep(Duration::from_millis(600));
        desk.click("a.mp4");
        desk.plays();
        // Which it was, and so it plays from then on.
        desk.key(Key::ArrowRight, Mods::empty());
        desk.plays();
        desk.key(Key::ArrowLeft, Mods::empty());
        desk.plays();
        assert!(why(&desk.w).is_none());
    }

    #[test]
    fn a_film_from_another_mac_is_written_out_only_to_be_opened_or_copied_and_once_it_is_whole() {
        let (mut viewer, source) = fetched(FILM);
        assert!(source.push(&FILM[..5000]));
        let lines = |viewer: &Viewer| {
            let lines = caption_lines(viewer.open.as_ref().unwrap(), 200, Instant::now());
            lines.into_iter().map(|(line, _)| line).collect::<Vec<_>>()
        };
        let said = lines(&viewer);
        assert_eq!(said[1], "loading\u{2026} 4.9 KB of 8.5 KB  \u{b7}  on mini");
        assert_eq!(said[2], "Esc: close");
        assert_eq!(viewer.film_to_open(), Some(None));
        assert!(viewer.copy_film() && viewer.temp.is_none() && viewer.copied.is_none());
        assert!(source.push(&FILM[5000..]));
        assert!(lines(&viewer)[2].contains("Return: open in QuickTime Player"));
        // Written off the main thread, whole, under its own name.
        assert_eq!(viewer.film_to_open(), Some(None));
        let began = Instant::now();
        while viewer.written.is_empty() {
            assert!(began.elapsed() < LONG);
            viewer.pump(|_| None, Instant::now());
            thread::sleep(Duration::from_millis(2));
        }
        let path = viewer.written.pop().unwrap();
        assert_eq!(path.file_name().unwrap(), "a.mp4");
        assert_eq!(std::fs::read(&path).unwrap(), FILM);
        assert!(viewer.copy_film());
        while viewer.copied.is_none() {
            assert!(began.elapsed() < LONG);
            viewer.pump(|_| None, Instant::now());
            thread::sleep(Duration::from_millis(2));
        }
        let copy = viewer.take_copy().unwrap();
        assert_eq!(copy.forms, [("public.file-url", address(&path))]);
        let beside = path.parent().unwrap().read_dir().unwrap().count();
        assert_eq!(beside, 1, "nothing half written is left");
        // It is all in memory, and gone when the viewer closes; the copies go
        // with the app.
        assert_eq!(Arc::strong_count(&source), 2);
        assert!(viewer.close(Win::Main));
        assert_eq!(Arc::strong_count(&source), 1);
        viewer.clean_up();
        assert!(!path.exists());
    }

    #[test]
    fn a_file_is_copied_as_its_address() {
        let address = |path: &str| String::from_utf8(address(path.as_ref())).unwrap();
        assert_eq!(address("/films/a-b_c.mp4"), "file:///films/a-b_c.mp4");
        assert_eq!(
            address("/My Films/50% \u{e9}#?.mov"),
            "file:///My%20Films/50%25%20%C3%A9%23%3F.mov"
        );
    }

    #[test]
    fn a_film_too_large_to_be_played_is_still_to_be_opened_here_and_not_from_elsewhere() {
        let (mut viewer, _) = fetched(FILM);
        let open = viewer.open.as_mut().unwrap();
        open.state = State::Failed(Refusal::FilmTooLarge(300 << 20));
        let said = |open: &Open| caption_lines(open, 200, Instant::now());
        let words = &said(open)[1].0;
        assert_eq!(words, "too large to play: 300.0 MB (200.0 MB at most)");
        assert!(!keys(open).opens);
        open.list[0].host = None;
        open.machine = None;
        open.list[0].path = "/films/a.mp4".to_owned();
        assert!(keys(open).opens);
        assert_eq!(viewer.film_to_open(), Some(Some("/films/a.mp4".into())));
    }
}
